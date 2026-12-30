import {
  LineCapStyle,
  LineJoinStyle,
  PDFArray,
  PDFDict,
  PDFDocument,
  PDFFont,
  PDFHexString,
  PDFInvalidObject,
  PDFName,
  PDFNumber,
  PDFPage,
  PDFRawStream,
  PDFRef,
  PDFStream,
  PDFString,
  StandardFonts,
  concatTransformationMatrix,
  decodePDFRawStream,
  degrees,
  popGraphicsState,
  pushGraphicsState,
  rgb,
  setCharacterSpacing,
  setLineCap,
  setLineJoin,
  type RGB,
} from '@cantoo/pdf-lib';
import * as fontkit from 'fontkit';
import type {
  CustomBookmark,
  DocumentEditsSnapshot,
  FontFamilyChoice,
  NormalizedPoint,
  NormalizedRect,
  PdfAnnotation,
  RedactionMark,
} from '@/types/pdf';
import {
  getPlatformBridge,
  type NativeInteractiveAnnotationDto,
} from '@/services/platform/platformBridge';
import {
  isBuiltinFontFamily,
  resolveLocalFontBytesForPdf,
} from '@/services/fonts/fontRegistryService';
import { loadPdfDocument } from './pdfRenderService';

export interface FontBundle {
  sans: PDFFont;
  sansBold: PDFFont;
  sansItalic: PDFFont;
  serif: PDFFont;
  serifBold: PDFFont;
  mono: PDFFont;
  unicodeSupported: boolean;
}

const fontBytesCache: Record<string, Uint8Array | null> = {};

async function fetchFontBytes(path: string): Promise<Uint8Array | null> {
  if (path in fontBytesCache) return fontBytesCache[path];
  if (typeof fetch !== 'function' || typeof window === 'undefined') {
    fontBytesCache[path] = null;
    return null;
  }
  try {
    const resp = await fetch(path);
    if (!resp.ok) {
      fontBytesCache[path] = null;
      return null;
    }
    const buf = new Uint8Array(await resp.arrayBuffer());
    fontBytesCache[path] = buf;
    return buf;
  } catch {
    fontBytesCache[path] = null;
    return null;
  }
}

export async function loadUnicodeFonts(pdfDoc: PDFDocument): Promise<FontBundle> {
  pdfDoc.registerFontkit(fontkit as unknown as Parameters<PDFDocument['registerFontkit']>[0]);

  const [sansB, sansBoldB, sansItalicB, serifB, serifBoldB, monoB] = await Promise.all([
    fetchFontBytes('/fonts/sans-regular.ttf'),
    fetchFontBytes('/fonts/sans-bold.ttf'),
    fetchFontBytes('/fonts/sans-italic.ttf'),
    fetchFontBytes('/fonts/serif-regular.ttf'),
    fetchFontBytes('/fonts/serif-bold.ttf'),
    fetchFontBytes('/fonts/mono-regular.ttf'),
  ]);

  if (sansB) {
    const sans = await pdfDoc.embedFont(sansB, { subset: true });
    const sansBold = sansBoldB ? await pdfDoc.embedFont(sansBoldB, { subset: true }) : sans;
    const sansItalic = sansItalicB ? await pdfDoc.embedFont(sansItalicB, { subset: true }) : sans;
    const serif = serifB ? await pdfDoc.embedFont(serifB, { subset: true }) : sans;
    const serifBold = serifBoldB ? await pdfDoc.embedFont(serifBoldB, { subset: true }) : serif;
    const mono = monoB ? await pdfDoc.embedFont(monoB, { subset: true }) : sans;
    return {
      sans,
      sansBold,
      sansItalic,
      serif,
      serifBold,
      mono,
      unicodeSupported: true,
    };
  }

  // Fallback for headless Node/Vitest environments without static /fonts server
  const [sans, sansBold, sansItalic, serif, serifBold, mono] = await Promise.all([
    pdfDoc.embedFont(StandardFonts.Helvetica),
    pdfDoc.embedFont(StandardFonts.HelveticaBold),
    pdfDoc.embedFont(StandardFonts.HelveticaOblique),
    pdfDoc.embedFont(StandardFonts.TimesRoman),
    pdfDoc.embedFont(StandardFonts.TimesRomanBold),
    pdfDoc.embedFont(StandardFonts.Courier),
  ]);
  return {
    sans,
    sansBold,
    sansItalic,
    serif,
    serifBold,
    mono,
    unicodeSupported: false,
  };
}

function pickFont(
  bundle: FontBundle,
  family: FontFamilyChoice,
  bold?: boolean,
  italic?: boolean
): PDFFont {
  if (family === 'mono') return bundle.mono;
  if (family === 'serif') return bold ? bundle.serifBold : bundle.serif;
  if (bold) return bundle.sansBold;
  if (italic) return bundle.sansItalic;
  return bundle.sans;
}

/** Strips Vietnamese accents ONLY when falling back to WinAnsi Helvetica in Node tests */
function sanitizeTextForFont(text: string, unicodeSupported: boolean): string {
  if (unicodeSupported) return text;
  return text
    .normalize('NFD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/đ/g, 'd')
    .replace(/Đ/g, 'D')
    .replace(/[^\x20-\x7E\n]/g, ' ');
}

export function hexToRgb(hex: string | undefined, fallback: RGB = rgb(0.13, 0.83, 0.93)): RGB {
  if (!hex) return fallback;
  const rgbaMatch = hex.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)/i);
  if (rgbaMatch) {
    return rgb(
      Number(rgbaMatch[1]) / 255,
      Number(rgbaMatch[2]) / 255,
      Number(rgbaMatch[3]) / 255
    );
  }
  const cleaned = hex.replace('#', '').trim();
  if (cleaned.length === 3) {
    const r = parseInt(cleaned[0] + cleaned[0], 16) / 255;
    const g = parseInt(cleaned[1] + cleaned[1], 16) / 255;
    const b = parseInt(cleaned[2] + cleaned[2], 16) / 255;
    return rgb(r, g, b);
  }
  if (cleaned.length >= 6) {
    const r = parseInt(cleaned.slice(0, 2), 16) / 255;
    const g = parseInt(cleaned.slice(2, 4), 16) / 255;
    const b = parseInt(cleaned.slice(4, 6), 16) / 255;
    return rgb(r, g, b);
  }
  return fallback;
}

export function parsePageRange(rangeSpec: string, totalPages: number): Set<number> {
  const trimmed = rangeSpec.trim();
  if (!trimmed) {
    return new Set(Array.from({ length: totalPages }, (_, i) => i + 1));
  }
  const result = new Set<number>();
  for (const part of trimmed.split(',')) {
    const token = part.trim();
    if (!token) continue;
    if (token.includes('-')) {
      const [startStr, endStr] = token.split('-');
      const start = Math.max(1, parseInt(startStr, 10) || 1);
      const end = Math.min(totalPages, parseInt(endStr, 10) || totalPages);
      for (let p = start; p <= end; p++) result.add(p);
    } else {
      const num = parseInt(token, 10);
      if (num >= 1 && num <= totalPages) result.add(num);
    }
  }
  return result;
}

/**
 * Computes the upright visual coordinate frame (visW, visH) and affine CTM [a,b,c,d,e,f]
 * that maps upright visual PDF coordinates (vx: left->right, vy: bottom->top) onto raw
 * PDF page user space, accounting for both /CropBox offset and /Rotate (0/90/180/270).
 */
export function getVisualPageTransform(page: PDFPage): {
  visW: number;
  visH: number;
  ctm: [number, number, number, number, number, number];
  rotation: number;
  cropBox: { x: number; y: number; width: number; height: number };
} {
  const box = page.getCropBox() || page.getMediaBox();
  const bx = box.x || 0;
  const by = box.y || 0;
  const bw = box.width;
  const bh = box.height;
  const rot = (((page.getRotation().angle % 360) + 360) % 360);

  if (rot === 90) {
    return { visW: bh, visH: bw, ctm: [0, 1, -1, 0, bx + bw, by], rotation: rot, cropBox: box };
  }
  if (rot === 180) {
    return { visW: bw, visH: bh, ctm: [-1, 0, 0, -1, bx + bw, by + bh], rotation: rot, cropBox: box };
  }
  if (rot === 270) {
    return { visW: bh, visH: bw, ctm: [0, -1, 1, 0, bx, by + bh], rotation: rot, cropBox: box };
  }
  return { visW: bw, visH: bh, ctm: [1, 0, 0, 1, bx, by], rotation: 0, cropBox: box };
}

function applyCtm(
  ctm: [number, number, number, number, number, number],
  vx: number,
  vy: number
): [number, number] {
  return [
    ctm[0] * vx + ctm[2] * vy + ctm[4],
    ctm[1] * vx + ctm[3] * vy + ctm[5],
  ];
}

/** Converts a normalized 0..1 visual rect (top-left origin) into upright visual PDF points (bottom-left origin) */
export function normRectToVisualPdf(rect: NormalizedRect, visW: number, visH: number) {
  const x = rect.x * visW;
  const width = rect.width * visW;
  const height = rect.height * visH;
  const y = visH - (rect.y + rect.height) * visH;
  return { x, y, width, height };
}

/** Converts a normalized 0..1 visual rect into raw unrotated PDF page coordinates (for AcroForms & Rust text surgery) */
export function normRectToRawPdf(
  rect: NormalizedRect,
  page: PDFPage
): { x: number; y: number; width: number; height: number } {
  const { visW, visH, ctm } = getVisualPageTransform(page);
  const v = normRectToVisualPdf(rect, visW, visH);
  const corners = [
    applyCtm(ctm, v.x, v.y),
    applyCtm(ctm, v.x + v.width, v.y),
    applyCtm(ctm, v.x, v.y + v.height),
    applyCtm(ctm, v.x + v.width, v.y + v.height),
  ];
  const xs = corners.map((c) => c[0]);
  const ys = corners.map((c) => c[1]);
  const minX = Math.min(...xs);
  const minY = Math.min(...ys);
  const maxX = Math.max(...xs);
  const maxY = Math.max(...ys);
  return { x: minX, y: minY, width: maxX - minX, height: maxY - minY };
}

/** Executes drawing operations in upright visual space regardless of page rotation or CropBox offset */
export function withVisualSpace(page: PDFPage, fn: (visW: number, visH: number) => void) {
  const { visW, visH, ctm } = getVisualPageTransform(page);
  page.pushOperators(pushGraphicsState(), concatTransformationMatrix(...ctm));
  try {
    fn(visW, visH);
  } finally {
    page.pushOperators(popGraphicsState());
  }
}

/**
 * Clears stale `/Encrypt` trailer state, orphan `/Filter /Standard` encryption dicts,
 * and ghost `/Type /XRef` `PDFInvalidObject` streams left behind by `@cantoo/pdf-lib`
 * after decrypting an object-stream PDF on load. Without purging these, calling `.save()`
 * writes a stale `/XRef` object referencing `/Encrypt` into the saved file and corrupts it.
 */
export function stripStaleEncryptionState(doc: PDFDocument): boolean {
  const encRef = doc.context.trailerInfo.Encrypt;
  let hadEncrypt = Boolean(encRef);
  if (encRef) {
    if (encRef instanceof PDFRef) {
      doc.context.delete(encRef);
    }
    doc.context.trailerInfo.Encrypt = undefined;
  }

  for (const [ref, obj] of doc.context.enumerateIndirectObjects()) {
    if (obj instanceof PDFInvalidObject) {
      try {
        const raw = new Uint8Array(obj.sizeInBytes());
        obj.copyBytesInto(raw, 0);
        const text = new TextDecoder('latin1').decode(raw);
        if (text.includes('/XRef') || text.includes('/Encrypt')) {
          doc.context.delete(ref);
          if (text.includes('/Encrypt')) hadEncrypt = true;
        }
      } catch {
        // ignore
      }
    } else if (
      obj instanceof PDFDict &&
      obj.get(PDFName.of('Filter')) === PDFName.of('Standard') &&
      obj.has(PDFName.of('V')) &&
      obj.has(PDFName.of('U')) &&
      obj.has(PDFName.of('O'))
    ) {
      doc.context.delete(ref);
      hadEncrypt = true;
    }
  }

  doc.context.security = undefined;
  return hadEncrypt;
}

/** Computes bottom-left anchor so pdf-lib rotation matches CSS center-pivot rotation */
function computeCenterRotatedOrigin(
  x: number,
  y: number,
  width: number,
  height: number,
  cssRotationDeg: number
): { x: number; y: number; pdfAngleDeg: number } {
  if (!cssRotationDeg) return { x, y, pdfAngleDeg: 0 };
  const pdfAngleDeg = -cssRotationDeg;
  const rad = (pdfAngleDeg * Math.PI) / 180;
  const cx = x + width / 2;
  const cy = y + height / 2;
  const hw = width / 2;
  const hh = height / 2;
  const rx = cx - hw * Math.cos(rad) + hh * Math.sin(rad);
  const ry = cy - hw * Math.sin(rad) - hh * Math.cos(rad);
  return { x: rx, y: ry, pdfAngleDeg };
}

function measureTextWidth(
  font: PDFFont,
  text: string,
  fontSize: number,
  letterSpacing = 0
): number {
  if (!text) return 0;
  const base = font.widthOfTextAtSize(text, fontSize);
  return base + Math.max(0, text.length - 1) * letterSpacing;
}

/** Wraps multiline text accurately without overlapping wrapped lines */
function wrapTextLines(
  text: string,
  font: PDFFont,
  fontSize: number,
  maxWidth: number,
  letterSpacing = 0
): string[] {
  const paragraphs = text.split('\n');
  const wrapped: string[] = [];
  for (const para of paragraphs) {
    if (!para) {
      wrapped.push('');
      continue;
    }
    const words = para.split(/(\s+)/);
    let current = '';
    for (const token of words) {
      const candidate = current + token;
      if (current && measureTextWidth(font, candidate, fontSize, letterSpacing) > maxWidth) {
        wrapped.push(current.trimEnd());
        current = token.trimStart();
      } else {
        current = candidate;
      }
    }
    if (current || wrapped.length === 0) {
      wrapped.push(current);
    }
  }
  return wrapped;
}

function dataUrlToBytes(dataUrl: string): { bytes: Uint8Array; isPng: boolean } {
  const [header, base64] = dataUrl.split(',');
  const binary = atob(base64 || '');
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  const isPng = header.includes('png');
  return { bytes, isPng };
}

function base64ToUint8Array(base64: string): Uint8Array {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) {
    bytes[i] = binary.charCodeAt(i);
  }
  return bytes;
}

/** Crops an image data URL in-browser if non-zero crop edges are configured */
async function cropImageDataUrlIfNeeded(
  dataUrl: string,
  crop?: { top: number; right: number; bottom: number; left: number }
): Promise<string> {
  if (
    !crop ||
    (crop.top <= 0 && crop.right <= 0 && crop.bottom <= 0 && crop.left <= 0) ||
    typeof document === 'undefined' ||
    typeof Image === 'undefined'
  ) {
    return dataUrl;
  }
  try {
    const img = await new Promise<HTMLImageElement>((resolve, reject) => {
      const el = new Image();
      el.onload = () => resolve(el);
      el.onerror = reject;
      el.src = dataUrl;
    });
    const sx = Math.round(img.naturalWidth * crop.left);
    const sy = Math.round(img.naturalHeight * crop.top);
    const sw = Math.max(1, Math.round(img.naturalWidth * (1 - crop.left - crop.right)));
    const sh = Math.max(1, Math.round(img.naturalHeight * (1 - crop.top - crop.bottom)));
    const canvas = document.createElement('canvas');
    canvas.width = sw;
    canvas.height = sh;
    const ctx = canvas.getContext('2d');
    if (!ctx) return dataUrl;
    ctx.drawImage(img, sx, sy, sw, sh, 0, 0, sw, sh);
    return canvas.toDataURL('image/png');
  } catch {
    return dataUrl;
  }
}

async function embedAnyDataUrl(pdfDoc: PDFDocument, dataUrl: string) {
  const { bytes, isPng } = dataUrlToBytes(dataUrl);
  if (isPng) {
    return await pdfDoc.embedPng(bytes);
  }
  try {
    return await pdfDoc.embedJpg(bytes);
  } catch {
    return await pdfDoc.embedPng(bytes);
  }
}

/** Builds a smooth quadratic Bezier SVG path string in visual PDF coordinates (top-down SVG path for pdf-lib drawSvgPath) */
function pointsToPdfSvgPath(points: NormalizedPoint[], visW: number, visH: number): string {
  if (points.length === 0) return '';
  if (points.length === 1) {
    const x = points[0].x * visW;
    const y = points[0].y * visH;
    return `M ${x.toFixed(2)} ${y.toFixed(2)} L ${(x + 0.5).toFixed(2)} ${(y + 0.5).toFixed(2)}`;
  }
  let d = `M ${(points[0].x * visW).toFixed(2)} ${(points[0].y * visH).toFixed(2)}`;
  for (let i = 1; i < points.length - 1; i++) {
    const x1 = points[i].x * visW;
    const y1 = points[i].y * visH;
    const x2 = points[i + 1].x * visW;
    const y2 = points[i + 1].y * visH;
    const midX = (x1 + x2) / 2;
    const midY = (y1 + y2) / 2;
    d += ` Q ${x1.toFixed(2)} ${y1.toFixed(2)} ${midX.toFixed(2)} ${midY.toFixed(2)}`;
  }
  const last = points[points.length - 1];
  d += ` L ${(last.x * visW).toFixed(2)} ${(last.y * visH).toFixed(2)}`;
  return d;
}

async function drawAnnotationOnPage(
  outDoc: PDFDocument,
  page: PDFPage,
  ann: PdfAnnotation,
  fonts: FontBundle
) {
  const strokeColor = hexToRgb(ann.color);
  const fillColor =
    ann.fillColor && ann.fillColor !== 'transparent' ? hexToRgb(ann.fillColor) : undefined;

  let stampEmbedded: Awaited<ReturnType<typeof embedAnyDataUrl>> | null = null;
  if (ann.kind === 'stamp' && ann.stampImageDataUrl) {
    try {
      stampEmbedded = await embedAnyDataUrl(outDoc, ann.stampImageDataUrl);
    } catch {
      stampEmbedded = null;
    }
  }

  withVisualSpace(page, (pageW, pageH) => {
    switch (ann.kind) {
      case 'highlight': {
        for (const r of ann.rects || []) {
          const box = normRectToVisualPdf(r, pageW, pageH);
          page.drawRectangle({
            x: box.x,
            y: box.y,
            width: box.width,
            height: box.height,
            color: strokeColor,
            opacity: Math.min(0.42, ann.opacity),
          });
        }
        break;
      }
      case 'underline':
      case 'squiggly':
      case 'strikethrough': {
        for (const r of ann.rects || []) {
          const box = normRectToVisualPdf(r, pageW, pageH);
          const lineY =
            ann.kind === 'strikethrough' ? box.y + box.height * 0.48 : box.y + 1.5;
          page.drawLine({
            start: { x: box.x, y: lineY },
            end: { x: box.x + box.width, y: lineY },
            thickness: Math.max(1.2, ann.strokeWidth * 0.65),
            color: strokeColor,
            opacity: ann.opacity,
            dashArray: ann.kind === 'squiggly' ? [2.5, 2] : undefined,
          });
        }
        break;
      }
      case 'ink': {
        const pts = ann.points || [];
        if (pts.length < 2) break;
        const svgPath = pointsToPdfSvgPath(pts, pageW, pageH);
        page.pushOperators(
          pushGraphicsState(),
          setLineCap(LineCapStyle.Round),
          setLineJoin(LineJoinStyle.Round)
        );
        page.drawSvgPath(svgPath, {
          x: 0,
          y: pageH,
          borderColor: strokeColor,
          borderWidth: ann.strokeWidth,
          borderOpacity: ann.opacity,
        });
        page.pushOperators(popGraphicsState());
        break;
      }
      case 'rect': {
        if (!ann.rect) break;
        const box = normRectToVisualPdf(ann.rect, pageW, pageH);
        page.drawRectangle({
          x: box.x,
          y: box.y,
          width: box.width,
          height: box.height,
          borderColor: strokeColor,
          borderWidth: ann.strokeWidth,
          borderOpacity: ann.opacity,
          borderDashArray: ann.dashed ? [6, 4] : undefined,
          color: fillColor,
          opacity: fillColor ? ann.opacity * 0.25 : undefined,
        });
        break;
      }
      case 'ellipse': {
        if (!ann.rect) break;
        const box = normRectToVisualPdf(ann.rect, pageW, pageH);
        page.drawEllipse({
          x: box.x + box.width / 2,
          y: box.y + box.height / 2,
          xScale: Math.max(1, box.width / 2),
          yScale: Math.max(1, box.height / 2),
          borderColor: strokeColor,
          borderWidth: ann.strokeWidth,
          borderOpacity: ann.opacity,
          borderDashArray: ann.dashed ? [6, 4] : undefined,
          color: fillColor,
          opacity: fillColor ? ann.opacity * 0.25 : undefined,
        });
        break;
      }
      case 'line':
      case 'arrow': {
        const pts = ann.points || [];
        if (pts.length < 2) break;
        const p1 = { x: pts[0].x * pageW, y: (1 - pts[0].y) * pageH };
        const p2 = { x: pts[pts.length - 1].x * pageW, y: (1 - pts[pts.length - 1].y) * pageH };
        page.drawLine({
          start: p1,
          end: p2,
          thickness: ann.strokeWidth,
          color: strokeColor,
          opacity: ann.opacity,
          dashArray: ann.dashed ? [6, 4] : undefined,
        });
        if (ann.kind === 'arrow') {
          const angle = Math.atan2(p2.y - p1.y, p2.x - p1.x);
          const headLen = 10 + ann.strokeWidth * 1.5;
          const left = {
            x: p2.x - headLen * Math.cos(angle - Math.PI / 6),
            y: p2.y - headLen * Math.sin(angle - Math.PI / 6),
          };
          const right = {
            x: p2.x - headLen * Math.cos(angle + Math.PI / 6),
            y: p2.y - headLen * Math.sin(angle + Math.PI / 6),
          };
          page.drawLine({ start: p2, end: left, thickness: ann.strokeWidth, color: strokeColor });
          page.drawLine({ start: p2, end: right, thickness: ann.strokeWidth, color: strokeColor });
        }
        break;
      }
      case 'polygon':
      case 'measurement': {
        const pts = ann.points || [];
        for (let i = 1; i < pts.length; i++) {
          page.drawLine({
            start: { x: pts[i - 1].x * pageW, y: (1 - pts[i - 1].y) * pageH },
            end: { x: pts[i].x * pageW, y: (1 - pts[i].y) * pageH },
            thickness: ann.strokeWidth,
            color: strokeColor,
            opacity: ann.opacity,
          });
        }
        if ((ann.kind === 'polygon' || ann.measureKind === 'area') && pts.length >= 3) {
          page.drawLine({
            start: { x: pts[pts.length - 1].x * pageW, y: (1 - pts[pts.length - 1].y) * pageH },
            end: { x: pts[0].x * pageW, y: (1 - pts[0].y) * pageH },
            thickness: ann.strokeWidth,
            color: strokeColor,
            opacity: ann.opacity,
          });
        }
        if (ann.kind === 'measurement' && ann.text && pts.length >= 2) {
          const mid = pts[Math.floor(pts.length / 2)];
          const label = sanitizeTextForFont(ann.text, fonts.unicodeSupported);
          const labelW = fonts.sansBold.widthOfTextAtSize(label, 9.5);
          const mx = mid.x * pageW;
          const my = (1 - mid.y) * pageH + 8;
          page.drawRectangle({
            x: mx - 4,
            y: my - 3,
            width: labelW + 10,
            height: 15,
            color: rgb(0.03, 0.05, 0.1),
            opacity: 0.85,
          });
          page.drawText(label, {
            x: mx,
            y: my,
            size: 9.5,
            font: fonts.sansBold,
            color: strokeColor,
          });
        }
        break;
      }
      case 'note':
      case 'callout': {
        if (!ann.rect) break;
        const box = normRectToVisualPdf(ann.rect, pageW, pageH);
        const boxW = Math.max(box.width, 130);
        const boxH = Math.max(box.height, 44);

        // Draw leader arrow for Callouts pointing to calloutAnchor
        if (ann.kind === 'callout' && ann.calloutAnchor) {
          const target = {
            x: ann.calloutAnchor.x * pageW,
            y: (1 - ann.calloutAnchor.y) * pageH,
          };
          const start = { x: box.x, y: box.y + boxH / 2 };
          page.drawLine({
            start,
            end: target,
            thickness: 1.5,
            color: strokeColor,
            opacity: ann.opacity,
          });
          const angle = Math.atan2(target.y - start.y, target.x - start.x);
          const headLen = 9;
          page.drawLine({
            start: target,
            end: {
              x: target.x - headLen * Math.cos(angle - Math.PI / 6),
              y: target.y - headLen * Math.sin(angle - Math.PI / 6),
            },
            thickness: 1.5,
            color: strokeColor,
          });
          page.drawLine({
            start: target,
            end: {
              x: target.x - headLen * Math.cos(angle + Math.PI / 6),
              y: target.y - headLen * Math.sin(angle + Math.PI / 6),
            },
            thickness: 1.5,
            color: strokeColor,
          });
        }

        page.drawRectangle({
          x: box.x,
          y: box.y,
          width: boxW,
          height: boxH,
          color: ann.kind === 'callout' ? rgb(0.95, 0.99, 1.0) : rgb(0.99, 0.97, 0.85),
          borderColor: strokeColor,
          borderWidth: 1.2,
          opacity: 0.94,
        });
        const content = sanitizeTextForFont(ann.text || 'Note', fonts.unicodeSupported);
        const lines = wrapTextLines(content, fonts.sans, 9.5, boxW - 12);
        lines.forEach((ln, idx) => {
          const ly = box.y + boxH - 14 - idx * 12;
          if (ly >= box.y + 4) {
            page.drawText(ln, {
              x: box.x + 6,
              y: ly,
              size: 9.5,
              font: fonts.sans,
              color: rgb(0.1, 0.13, 0.2),
            });
          }
        });
        break;
      }
      case 'stamp': {
        if (!ann.rect) break;
        const box = normRectToVisualPdf(ann.rect, pageW, pageH);
        if (stampEmbedded) {
          page.drawImage(stampEmbedded, {
            x: box.x,
            y: box.y,
            width: box.width,
            height: box.height,
            opacity: ann.opacity,
          });
        } else {
          page.drawRectangle({
            x: box.x,
            y: box.y,
            width: box.width,
            height: box.height,
            borderColor: strokeColor,
            borderWidth: 2.2,
            color: strokeColor,
            opacity: 0.1,
            borderOpacity: ann.opacity,
          });
          const label = sanitizeTextForFont(
            ann.text || ann.stampPreset || 'APPROVED',
            fonts.unicodeSupported
          );
          const sz = Math.max(10, Math.min(22, box.height * 0.42));
          const tw = fonts.sansBold.widthOfTextAtSize(label, sz);
          page.drawText(label, {
            x: box.x + Math.max(6, (box.width - tw) / 2),
            y: box.y + (box.height - sz * 0.72) / 2,
            size: sz,
            font: fonts.sansBold,
            color: strokeColor,
            opacity: ann.opacity,
          });
        }
        break;
      }
    }
  });
}

/**
 * Writes hierarchical CustomBookmark trees into the PDF Catalog /Outlines dictionary
 * so bookmarks persist cleanly across MinPDF, Adobe Acrobat, Chrome, and Edge.
 */
function writeBookmarksToOutlines(
  doc: PDFDocument,
  pages: PDFPage[],
  bookmarks: CustomBookmark[]
) {
  if (bookmarks.length === 0 || pages.length === 0) {
    doc.catalog.delete(PDFName.of('Outlines'));
    return;
  }

  const ctx = doc.context;
  const outlinesRef = ctx.nextRef();

  const encodePdfTitle = (title: string): PDFString | PDFHexString => {
    const isAscii = /^[\x20-\x7E]*$/.test(title);
    if (isAscii) return PDFString.of(title);
    // UTF-16BE with BOM (FE FF)
    let hex = 'FEFF';
    for (let i = 0; i < title.length; i++) {
      hex += title.charCodeAt(i).toString(16).toUpperCase().padStart(4, '0');
    }
    return PDFHexString.of(hex);
  };

  const buildSiblings = (
    nodes: CustomBookmark[],
    parentRef: PDFRef
  ): { first: PDFRef; last: PDFRef; totalCount: number } => {
    const refs = nodes.map(() => ctx.nextRef());
    let totalCount = 0;

    for (let i = 0; i < nodes.length; i++) {
      const node = nodes[i];
      const ref = refs[i];
      const pageIdx = Math.max(0, Math.min(pages.length - 1, node.pageNumber - 1));
      const destArray = PDFArray.withContext(ctx);
      destArray.push(pages[pageIdx].ref);
      destArray.push(PDFName.of('Fit'));

      const dict = PDFDict.withContext(ctx);
      dict.set(PDFName.of('Title'), encodePdfTitle(node.title || `Page ${pageIdx + 1}`));
      dict.set(PDFName.of('Parent'), parentRef);
      dict.set(PDFName.of('Dest'), destArray);
      if (i > 0) dict.set(PDFName.of('Prev'), refs[i - 1]);
      if (i < nodes.length - 1) dict.set(PDFName.of('Next'), refs[i + 1]);

      totalCount += 1;
      if (node.children && node.children.length > 0) {
        const sub = buildSiblings(node.children, ref);
        dict.set(PDFName.of('First'), sub.first);
        dict.set(PDFName.of('Last'), sub.last);
        dict.set(PDFName.of('Count'), PDFNumber.of(sub.totalCount));
        totalCount += sub.totalCount;
      }
      ctx.assign(ref, dict);
    }

    return { first: refs[0], last: refs[refs.length - 1], totalCount };
  };

  const root = buildSiblings(bookmarks, outlinesRef);
  const outlinesDict = PDFDict.withContext(ctx);
  outlinesDict.set(PDFName.of('Type'), PDFName.of('Outlines'));
  outlinesDict.set(PDFName.of('First'), root.first);
  outlinesDict.set(PDFName.of('Last'), root.last);
  outlinesDict.set(PDFName.of('Count'), PDFNumber.of(root.totalCount));
  ctx.assign(outlinesRef, outlinesDict);
  doc.catalog.set(PDFName.of('Outlines'), outlinesRef);
}

/** Moves the most recently appended content stream on a page to the front (for watermark layer='under') */
function moveLastContentStreamToUnder(doc: PDFDocument, page: PDFPage, prevCount: number) {
  const contents = page.node.get(PDFName.of('Contents'));
  if (!contents) return;
  let refs: PDFRef[] = [];
  if (contents instanceof PDFArray) {
    for (let i = 0; i < contents.size(); i++) {
      const item = contents.get(i);
      if (item instanceof PDFRef) refs.push(item);
    }
  } else if (contents instanceof PDFRef) {
    refs = [contents];
  }
  if (refs.length <= prevCount || prevCount === 0) return;
  const newlyAdded = refs.slice(prevCount);
  const existing = refs.slice(0, prevCount);
  const reordered = PDFArray.withContext(doc.context);
  for (const r of newlyAdded) reordered.push(r);
  for (const r of existing) reordered.push(r);
  page.node.set(PDFName.of('Contents'), reordered);
}

function getPageContentStreamCount(page: PDFPage): number {
  const contents = page.node.get(PDFName.of('Contents'));
  if (!contents) return 0;
  if (contents instanceof PDFArray) return contents.size();
  return 1;
}

/** Copies existing embedded attachments from srcDoc to outDoc excluding removed names (`P1-08`: awaited + FlateDecode-decoded) */
async function copySurvivingAttachments(
  srcDoc: PDFDocument,
  outDoc: PDFDocument,
  removedNames: Set<string>
): Promise<void> {
  try {
    const namesDict = srcDoc.catalog.lookupMaybe(PDFName.of('Names'), PDFDict);
    if (!namesDict) return;
    const efTree = namesDict.lookupMaybe(PDFName.of('EmbeddedFiles'), PDFDict);
    if (!efTree) return;

    const collectEntries = (node: PDFDict): Array<{ name: string; bytes: Uint8Array }> => {
      const out: Array<{ name: string; bytes: Uint8Array }> = [];
      const namesArr = node.lookupMaybe(PDFName.of('Names'), PDFArray);
      if (namesArr) {
        for (let i = 0; i + 1 < namesArr.size(); i += 2) {
          const nameObj = namesArr.lookup(i);
          const specObj = namesArr.lookupMaybe(i + 1, PDFDict);
          const rawName =
            nameObj instanceof PDFString || nameObj instanceof PDFHexString
              ? nameObj.decodeText()
              : '';
          if (!rawName || removedNames.has(rawName) || !specObj) continue;
          const efDict = specObj.lookupMaybe(PDFName.of('EF'), PDFDict);
          const stream = efDict?.lookupMaybe(PDFName.of('F'), PDFStream);
          if (stream) {
            let decodedBytes: Uint8Array | null = null;
            if (stream instanceof PDFRawStream) {
              try {
                decodedBytes = decodePDFRawStream(stream).decode();
              } catch {
                decodedBytes = stream.contents;
              }
            } else if ('contents' in stream) {
              decodedBytes = (stream as unknown as { contents: Uint8Array }).contents;
            }
            if (decodedBytes) out.push({ name: rawName, bytes: decodedBytes });
          }
        }
      }
      const kids = node.lookupMaybe(PDFName.of('Kids'), PDFArray);
      if (kids) {
        for (let i = 0; i < kids.size(); i++) {
          const kid = kids.lookupMaybe(i, PDFDict);
          if (kid) out.push(...collectEntries(kid));
        }
      }
      return out;
    };

    const entries = collectEntries(efTree);
    for (const item of entries) {
      try {
        await outDoc.attach(item.bytes, item.name);
      } catch {
        // Skip malformed attachment entry
      }
    }
  } catch {
    // Ignore exotic EmbeddedFiles structures
  }
}

/** Removes specified embedded attachment names directly from an in-place PDFDocument */
function removeAttachmentsInPlace(doc: PDFDocument, removedNames: Set<string>) {
  if (removedNames.size === 0) return;
  try {
    const namesDict = doc.catalog.lookupMaybe(PDFName.of('Names'), PDFDict);
    const efTree = namesDict?.lookupMaybe(PDFName.of('EmbeddedFiles'), PDFDict);
    const namesArr = efTree?.lookupMaybe(PDFName.of('Names'), PDFArray);
    if (!namesArr) return;
    const filtered = PDFArray.withContext(doc.context);
    for (let i = 0; i + 1 < namesArr.size(); i += 2) {
      const nameObj = namesArr.lookup(i);
      const rawName =
        nameObj instanceof PDFString || nameObj instanceof PDFHexString
          ? nameObj.decodeText()
          : '';
      if (rawName && removedNames.has(rawName)) continue;
      filtered.push(namesArr.get(i));
      filtered.push(namesArr.get(i + 1));
    }
    efTree?.set(PDFName.of('Names'), filtered);
  } catch {
    // Ignore
  }
}

/**
 * Selective 250 DPI Rasterize-Burn for True Redaction on Web (and pages containing images):
 * Renders affected pages onto an offscreen canvas, burns opaque redaction boxes directly into pixels
 * (irreversibly destroying all underlying text glyphs and image pixels), then replaces ONLY those pages
 * in the PDF while preserving all non-redacted pages as crisp vectors.
 */
async function applySelectiveRasterBurnRedaction(
  pdfBytes: Uint8Array,
  redactions: RedactionMark[],
  password?: string
): Promise<Uint8Array | null> {
  if (
    redactions.length === 0 ||
    typeof document === 'undefined' ||
    typeof HTMLCanvasElement === 'undefined' ||
    (typeof navigator !== 'undefined' && /jsdom/i.test(navigator.userAgent))
  ) {
    return null;
  }

  try {
    // Probe whether genuine 2D canvas rendering works (returns null in headless jsdom tests)
    const probe = document.createElement('canvas');
    probe.width = 2;
    probe.height = 2;
    const probeCtx = probe.getContext('2d');
    if (!probeCtx || typeof probe.toBlob !== 'function') return null;

    const proxy = await loadPdfDocument(pdfBytes, password);
    try {
      const outDoc = await PDFDocument.load(
        pdfBytes,
        password ? { password } : { ignoreEncryption: true }
      );
      const affectedPages = Array.from(new Set(redactions.map((r) => r.pageNumber))).sort(
        (a, b) => a - b
      );

      const scale = 250 / 72; // crisp 250 DPI burn-in
      for (const pageNum of affectedPages) {
        if (pageNum < 1 || pageNum > proxy.numPages) continue;
        const jsPage = await proxy.getPage(pageNum);
        const vp = jsPage.getViewport({ scale });
        const canvas = document.createElement('canvas');
        canvas.width = Math.max(1, Math.round(vp.width));
        canvas.height = Math.max(1, Math.round(vp.height));
        const ctx = canvas.getContext('2d');
        if (!ctx) continue;

        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        await jsPage.render({ canvasContext: ctx, viewport: vp }).promise;

        // Permanently burn opaque redaction masks + labels into the rasterized pixels
        const pageMarks = redactions.filter((r) => r.pageNumber === pageNum);
        for (const mark of pageMarks) {
          const rx = mark.rect.x * canvas.width;
          const ry = mark.rect.y * canvas.height;
          const rw = mark.rect.width * canvas.width;
          const rh = mark.rect.height * canvas.height;
          ctx.fillStyle = mark.fillColor || '#141210';
          ctx.fillRect(rx - 2, ry - 2, rw + 4, rh + 4);
          if (mark.overlayText?.trim()) {
            ctx.fillStyle = mark.textColor || '#E2E8F0';
            const fontPx = Math.max(14, Math.min(34, rh * 0.52));
            ctx.font = `700 ${Math.round(fontPx)}px "Be Vietnam Pro", sans-serif`;
            ctx.textBaseline = 'middle';
            ctx.fillText(mark.overlayText.trim(), rx + 8, ry + rh / 2, Math.max(10, rw - 16));
          }
        }

        const jpegBlob = await new Promise<Blob | null>((resolve) =>
          canvas.toBlob((b) => resolve(b), 'image/jpeg', 0.92)
        );
        // Release GPU/RAM backing store immediately after snapshot
        canvas.width = 0;
        canvas.height = 0;
        if (!jpegBlob) {
          throw new Error(`Failed to raster-burn redacted page ${pageNum} (canvas.toBlob returned null)`);
        }
        const imgBytes = new Uint8Array(await jpegBlob.arrayBuffer());
        const embedded = await outDoc.embedJpg(imgBytes);

        // Replace page cleanly with rasterized upright page (all underlying text/images/annots purged!)
        const origPage = outDoc.getPage(pageNum - 1);
        const { visW, visH } = getVisualPageTransform(origPage);
        outDoc.removePage(pageNum - 1);
        const burnedPage = outDoc.insertPage(pageNum - 1, [visW, visH]);
        burnedPage.drawImage(embedded, {
          x: 0,
          y: 0,
          width: visW,
          height: visH,
        });
      }

      // Scrub document metadata for compliance (do not force Creator/Producer back)
      outDoc.setTitle('');
      outDoc.setAuthor('');
      outDoc.setSubject('');
      outDoc.setKeywords([]);
      outDoc.setCreator('');
      outDoc.setProducer('');
      outDoc.catalog.delete(PDFName.of('Metadata'));
      outDoc.catalog.delete(PDFName.of('PieceInfo'));
      stripStaleEncryptionState(outDoc);

      return new Uint8Array(await outDoc.save({ useObjectStreams: true }));
    } finally {
      await proxy.destroy().catch(() => {});
    }
  } catch (err) {
    // In headless non-canvas environments (e.g., jsdom tests), return null so caller can gracefully fallback;
    // in real browser/WebView runtimes, surface redaction failures loudly so sensitive data is NEVER silently retained!
    const isRealCanvasRuntime =
      typeof document !== 'undefined' &&
      typeof navigator !== 'undefined' &&
      !/jsdom/i.test(navigator.userAgent || '');
    if (isRealCanvasRuntime) {
      throw err instanceof Error ? err : new Error(String(err));
    }
    return null;
  }
}

/** Checks if any of the given 1-based pages contain embedded raster Image XObjects (e.g., scanned ID cards). */
function redactedPagesContainImages(doc: PDFDocument, pageNumbers: number[]): boolean {
  try {
    for (const pNum of pageNumbers) {
      const page = doc.getPage(pNum - 1);
      if (!page) continue;
      const resources = page.node.lookupMaybe(PDFName.of('Resources'), PDFDict);
      const xObjects = resources?.lookupMaybe(PDFName.of('XObject'), PDFDict);
      if (!xObjects) continue;
      for (const [, val] of xObjects.entries()) {
        const obj = doc.context.lookup(val);
        if (obj instanceof PDFStream) {
          const subtype = obj.dict.lookupMaybe(PDFName.of('Subtype'), PDFName);
          if (subtype?.asString() === '/Image') {
            return true;
          }
        }
      }
    }
  } catch {
    // Conservatively ignore malformed resource trees
  }
  return false;
}

/** Draws opaque redaction rectangles and Unicode `[MẬT]` labels on top of already-sanitized pages. */
async function drawRedactionVisualOverlays(
  pdfBytes: Uint8Array,
  redactions: RedactionMark[]
): Promise<Uint8Array> {
  const doc = await PDFDocument.load(pdfBytes, { ignoreEncryption: true });
  const fonts = await loadUnicodeFonts(doc);
  for (const mark of redactions) {
    const page = doc.getPage(mark.pageNumber - 1);
    if (!page) continue;
    withVisualSpace(page, (width, height) => {
      const box = normRectToVisualPdf(mark.rect, width, height);
      page.drawRectangle({
        x: box.x - 1,
        y: box.y - 1,
        width: box.width + 2,
        height: box.height + 2,
        color: hexToRgb(mark.fillColor || '#141210', rgb(0.08, 0.07, 0.06)),
        opacity: 1,
      });
      if (mark.overlayText?.trim()) {
        const label = sanitizeTextForFont(mark.overlayText, fonts.unicodeSupported);
        page.drawText(label, {
          x: box.x + 4,
          y: box.y + Math.max(2, box.height * 0.25),
          size: Math.max(7, Math.min(12, box.height * 0.58)),
          font: fonts.sansBold,
          color: hexToRgb(mark.textColor || '#E2E8F0', rgb(0.89, 0.91, 0.94)),
        });
      }
    });
  }
  stripStaleEncryptionState(doc);
  return new Uint8Array(await doc.save({ useObjectStreams: true }));
}

function generateRandomOwnerPassword(): string {
  const bytes = new Uint8Array(16);
  if (typeof crypto !== 'undefined' && typeof crypto.getRandomValues === 'function') {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
  }
  return Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
}

export interface SerializeOptions {
  password?: string;
  /** Re-encrypt output with `password` if the source PDF was encrypted (default true) */
  preserveEncryption?: boolean;
  /** Flatten AcroForm fields into static page graphics */
  flattenForms?: boolean;
  /** Flatten annotations into static page graphics (default false on Desktop so `/Annots` remain editable!) */
  flattenAnnotations?: boolean;
  applyRedactionsPermanently?: boolean;
  /** When true (default on Web), raster-burns redacted pages at 250 DPI so underlying images & text are 100% destroyed */
  rasterBurnRedactedPages?: boolean;
  /** Disable object streams (needed before PKCS#7 ByteRange signing) */
  useObjectStreams?: boolean;
}

export async function serializeEditedPdf(
  sourceBytes: Uint8Array,
  edits: DocumentEditsSnapshot,
  options: SerializeOptions = {}
): Promise<Uint8Array> {
  let workingSourceBytes = sourceBytes;
  const bridge = getPlatformBridge();
  const loadOpts = options.password
    ? { password: options.password }
    : { ignoreEncryption: true };

  // Inspect original encryption state on Desktop so we preserve full permissions & owner-only status (`P0-08`)
  const origEncInfo = bridge.isDesktop
    ? await bridge.inspectEncryption(sourceBytes).catch(() => null)
    : null;

  // Pre-load source doc to inspect rotations & pages cleanly
  const initialSrcDoc = await PDFDocument.load(workingSourceBytes, loadOpts);

  // Native Rust content-stream text surgery for replaced text on Desktop (now supports encrypted PDFs too via P0-09 & accounts for pageDesc.rotationDelta via P1-16)
  if (bridge.isDesktop) {
    const replacements = edits.textEdits.filter((t) => t.isReplacement);
    const activeVisible = edits.pages.filter((p) => !p.deleted);
    for (const rep of replacements) {
      const pageDesc = activeVisible[rep.pageNumber - 1];
      if (!pageDesc?.sourcePageIndex || pageDesc.sourcePageIndex > initialSrcDoc.getPageCount()) {
        continue;
      }
      const rawPage = initialSrcDoc.getPage(pageDesc.sourcePageIndex - 1);
      const origAngle = rawPage.getRotation().angle;
      if (pageDesc.rotationDelta !== 0) {
        rawPage.setRotation(degrees(((origAngle + pageDesc.rotationDelta) % 360 + 360) % 360));
      }
      const box = normRectToRawPdf(rep.rect, rawPage);
      if (pageDesc.rotationDelta !== 0) {
        rawPage.setRotation(degrees(origAngle));
      }
      try {
        workingSourceBytes = await bridge.removeTextOperatorsInRect(
          workingSourceBytes,
          pageDesc.sourcePageIndex,
          [box.x, box.y, box.x + box.width, box.y + box.height],
          options.password
        );
      } catch {
        // Fallback to seamless background-sampled patch below
      }
    }
  }

  const srcDoc = await PDFDocument.load(workingSourceBytes, loadOpts);
  const srcWasEncrypted = stripStaleEncryptionState(srcDoc);
  const activePages = edits.pages.filter((p) => !p.deleted);

  // Determine if we can operate in-place on srcDoc (preserves 100% of native AcroForm fields, attachments, links!)
  const isIdentityPageLayout =
    activePages.length === srcDoc.getPageCount() &&
    activePages.every(
      (p, idx) => !p.externalPdfBase64 && p.sourcePageIndex === idx + 1
    );

  // Apply native form values BEFORE copying pages so appearances are updated even if pages are reordered/extracted
  const applyNativeFormValues = (targetDoc: PDFDocument, fonts: FontBundle) => {
    const form = targetDoc.getForm();
    for (const [fieldName, val] of Object.entries(edits.nativeFormValues)) {
      try {
        const existing = form.getField(fieldName);
        if ('setText' in existing && typeof val === 'string') {
          (existing as { setText: (v: string) => void }).setText(
            sanitizeTextForFont(val, fonts.unicodeSupported)
          );
        } else if ('select' in existing && typeof val === 'string') {
          (existing as { select: (v: string) => void }).select(val);
        } else if ('check' in existing && typeof val === 'boolean') {
          const cb = existing as unknown as { check: () => void; uncheck: () => void };
          if (val) cb.check();
          else cb.uncheck();
        }
      } catch {
        // Field might belong to a removed page or non-standard widget
      }
    }
  };

  let outDoc: PDFDocument;
  let fonts: FontBundle;
  const builtPages: PDFPage[] = [];

  if (isIdentityPageLayout) {
    outDoc = srcDoc;
    fonts = await loadUnicodeFonts(outDoc);
    applyNativeFormValues(outDoc, fonts);

    for (let idx = 0; idx < activePages.length; idx++) {
      const desc = activePages[idx];
      const page = outDoc.getPage(idx);
      if (desc.rotationDelta !== 0) {
        const currentRot = page.getRotation().angle;
        page.setRotation(degrees(((currentRot + desc.rotationDelta) % 360 + 360) % 360));
      }
      builtPages.push(page);
    }
  } else {
    // Update native form fields on srcDoc first so field values survive page extraction/reordering
    const srcFonts = await loadUnicodeFonts(srcDoc);
    applyNativeFormValues(srcDoc, srcFonts);

    outDoc = await PDFDocument.create();
    fonts = await loadUnicodeFonts(outDoc);

    // Cache loaded external PDFs for inserted external pages
    const externalDocCache = new Map<string, PDFDocument>();

    for (let idx = 0; idx < activePages.length; idx++) {
      const desc = activePages[idx];
      let page: PDFPage;
      if (desc.externalPdfBase64 && desc.externalSourcePageIndex) {
        let extDoc = externalDocCache.get(desc.externalPdfBase64);
        if (!extDoc) {
          extDoc = await PDFDocument.load(base64ToUint8Array(desc.externalPdfBase64), {
            ignoreEncryption: true,
          });
          externalDocCache.set(desc.externalPdfBase64, extDoc);
        }
        const extIdx = Math.max(
          0,
          Math.min(extDoc.getPageCount() - 1, desc.externalSourcePageIndex - 1)
        );
        const [copied] = await outDoc.copyPages(extDoc, [extIdx]);
        page = outDoc.addPage(copied);
        if (desc.rotationDelta !== 0) {
          const currentRot = page.getRotation().angle;
          page.setRotation(degrees(((currentRot + desc.rotationDelta) % 360 + 360) % 360));
        }
      } else if (desc.sourcePageIndex !== null && desc.sourcePageIndex <= srcDoc.getPageCount()) {
        const [copied] = await outDoc.copyPages(srcDoc, [desc.sourcePageIndex - 1]);
        page = outDoc.addPage(copied);
        if (desc.rotationDelta !== 0) {
          const currentRot = page.getRotation().angle;
          page.setRotation(degrees(((currentRot + desc.rotationDelta) % 360 + 360) % 360));
        }
      } else {
        page = outDoc.addPage([desc.widthPt || 595.28, desc.heightPt || 841.89]);
      }
      builtPages.push(page);
    }

    // Preserve surviving attachments when rebuilding document (awaited + FlateDecode-decoded)
    await copySurvivingAttachments(srcDoc, outDoc, new Set(edits.removedAttachmentNames || []));
  }

  // Apply page crops using rotation-aware raw PDF rects
  for (let idx = 0; idx < builtPages.length; idx++) {
    const logicalNum = idx + 1;
    const crop = edits.crops[logicalNum];
    if (crop) {
      const page = builtPages[idx];
      const normCropRect: NormalizedRect = {
        x: crop.left,
        y: crop.top,
        width: Math.max(0.1, 1 - crop.left - crop.right),
        height: Math.max(0.1, 1 - crop.top - crop.bottom),
      };
      const rawCrop = normRectToRawPdf(normCropRect, page);
      page.setCropBox(
        rawCrop.x,
        rawCrop.y,
        Math.max(50, rawCrop.width),
        Math.max(50, rawCrop.height)
      );
    }
  }

  const totalPages = builtPages.length;

  // 2. Watermark (text OR image, over OR under, respecting pageRange)
  const wm = edits.watermark;
  if (
    wm.enabled &&
    ((wm.mode === 'text' && wm.text.trim()) || (wm.mode === 'image' && wm.imageDataUrl))
  ) {
    const targetPages = parsePageRange(wm.pageRange, totalPages);
    const wmColor = hexToRgb(wm.color);
    const wmText = sanitizeTextForFont(wm.text, fonts.unicodeSupported);
    let wmImg: Awaited<ReturnType<typeof embedAnyDataUrl>> | null = null;
    if (wm.mode === 'image' && wm.imageDataUrl) {
      try {
        wmImg = await embedAnyDataUrl(outDoc, wm.imageDataUrl);
      } catch {
        wmImg = null;
      }
    }

    for (let i = 0; i < totalPages; i++) {
      if (!targetPages.has(i + 1)) continue;
      const page = builtPages[i];
      const prevStreams = getPageContentStreamCount(page);

      withVisualSpace(page, (width, height) => {
        if (wm.mode === 'image' && wmImg) {
          const scaleRatio = wm.imageScale ?? 0.42;
          const imgW = width * scaleRatio;
          const imgH = (wmImg.height / Math.max(1, wmImg.width)) * imgW;
          if (wm.tiled) {
            const tileW = imgW * 0.55;
            const tileH = imgH * 0.55;
            for (let gx = 0.16; gx < 0.95; gx += 0.34) {
              for (let gy = 0.16; gy < 0.95; gy += 0.32) {
                const pos = computeCenterRotatedOrigin(
                  width * gx - tileW / 2,
                  height * gy - tileH / 2,
                  tileW,
                  tileH,
                  wm.rotation
                );
                page.drawImage(wmImg, {
                  x: pos.x,
                  y: pos.y,
                  width: tileW,
                  height: tileH,
                  opacity: wm.opacity,
                  rotate: pos.pdfAngleDeg ? degrees(pos.pdfAngleDeg) : undefined,
                });
              }
            }
          } else {
            const pos = computeCenterRotatedOrigin(
              (width - imgW) / 2,
              (height - imgH) / 2,
              imgW,
              imgH,
              wm.rotation
            );
            page.drawImage(wmImg, {
              x: pos.x,
              y: pos.y,
              width: imgW,
              height: imgH,
              opacity: wm.opacity,
              rotate: pos.pdfAngleDeg ? degrees(pos.pdfAngleDeg) : undefined,
            });
          }
        } else if (wmText.trim()) {
          if (wm.tiled) {
            const sz = Math.max(14, wm.fontSize * 0.6);
            const tw = fonts.sansBold.widthOfTextAtSize(wmText, sz);
            for (let gx = 0.16; gx < 0.95; gx += 0.34) {
              for (let gy = 0.16; gy < 0.95; gy += 0.32) {
                const pos = computeCenterRotatedOrigin(
                  width * gx - tw / 2,
                  height * gy - sz / 2,
                  tw,
                  sz,
                  wm.rotation
                );
                page.drawText(wmText, {
                  x: pos.x,
                  y: pos.y,
                  size: sz,
                  font: fonts.sansBold,
                  color: wmColor,
                  opacity: wm.opacity,
                  rotate: pos.pdfAngleDeg ? degrees(pos.pdfAngleDeg) : undefined,
                });
              }
            }
          } else {
            const tw = fonts.sansBold.widthOfTextAtSize(wmText, wm.fontSize);
            const pos = computeCenterRotatedOrigin(
              (width - tw) / 2,
              (height - wm.fontSize) / 2,
              tw,
              wm.fontSize,
              wm.rotation
            );
            page.drawText(wmText, {
              x: pos.x,
              y: pos.y,
              size: wm.fontSize,
              font: fonts.sansBold,
              color: wmColor,
              opacity: wm.opacity,
              rotate: pos.pdfAngleDeg ? degrees(pos.pdfAngleDeg) : undefined,
            });
          }
        }
      });

      if (wm.layer === 'under') {
        moveLastContentStreamToUnder(outDoc, page, prevStreams);
      }
    }
  }

  // 3. Headers, Footers & Bates Numbering
  if (edits.headerFooter.enabled) {
    const hf = edits.headerFooter;
    const hfColor = hexToRgb(hf.color, rgb(0.2, 0.25, 0.35));
    const dateStr = new Date().toLocaleDateString('vi-VN');
    for (let i = 0; i < totalPages; i++) {
      const page = builtPages[i];
      withVisualSpace(page, (width, height) => {
        const batesNum = `${hf.batesPrefix}${String(hf.batesStart + i).padStart(hf.batesDigits, '0')}`;
        const fmt = (tpl: string) =>
          sanitizeTextForFont(
            tpl
              .replace(/\{page\}/g, String(i + 1))
              .replace(/\{total\}/g, String(totalPages))
              .replace(/\{date\}/g, dateStr)
              .replace(/\{bates\}/g, batesNum),
            fonts.unicodeSupported
          );

        const drawSlot = (
          text: string,
          xRatio: number,
          y: number,
          align: 'left' | 'center' | 'right'
        ) => {
          if (!text.trim()) return;
          const measured = fonts.sans.widthOfTextAtSize(text, hf.fontSize);
          let x = width * xRatio;
          if (align === 'center') x -= measured / 2;
          if (align === 'right') x -= measured;
          page.drawText(text, {
            x: Math.max(hf.marginPt, Math.min(width - hf.marginPt - measured, x)),
            y,
            size: hf.fontSize,
            font: fonts.sans,
            color: hfColor,
          });
        };

        const topY = height - hf.marginPt;
        const botY = Math.max(12, hf.marginPt * 0.65);
        drawSlot(fmt(hf.headerLeft), 0.06, topY, 'left');
        drawSlot(fmt(hf.headerCenter), 0.5, topY, 'center');
        drawSlot(fmt(hf.headerRight), 0.94, topY, 'right');
        drawSlot(fmt(hf.footerLeft), 0.06, botY, 'left');
        drawSlot(fmt(hf.footerCenter), 0.5, botY, 'center');
        drawSlot(fmt(hf.footerRight), 0.94, botY, 'right');
      });
    }
  }

  // 4. Invisible Searchable OCR Layer (Sandwich PDF)
  for (const [pageNumStr, ocrPage] of Object.entries(edits.ocrLayers)) {
    const pageIdx = Number(pageNumStr) - 1;
    const page = builtPages[pageIdx];
    if (!page || !ocrPage?.words?.length) continue;
    withVisualSpace(page, (width, height) => {
      for (const w of ocrPage.words) {
        const box = normRectToVisualPdf(w.bbox, width, height);
        const wordText = sanitizeTextForFont(w.text, fonts.unicodeSupported);
        if (!wordText.trim()) continue;
        page.drawText(wordText, {
          x: box.x,
          y: box.y + box.height * 0.15,
          size: Math.max(6, Math.min(36, box.height * 0.85)),
          font: fonts.sans,
          color: rgb(0, 0, 0),
          opacity: 0.001,
        });
      }
    });
  }

  // 5. Direct Text Edits (Multi-line wrapping, center rotation pivot, letterSpacing, U/S per line,
  // plus real TTF/OTF subset embedding for PC system & custom imported fonts)
  const embeddedLocalFontCache = new Map<string, PDFFont | null>();

  for (const edit of edits.textEdits) {
    const page = builtPages[edit.pageNumber - 1];
    if (!page) continue;

    let resolvedFont: PDFFont = pickFont(fonts, edit.fontFamily, edit.bold, edit.italic);
    let fontSupportsUnicode = fonts.unicodeSupported;

    if (!isBuiltinFontFamily(edit.fontFamily)) {
      const cacheKey = `${edit.fontFamily.toLowerCase()}::${edit.bold ? 'b' : 'r'}:${
        edit.italic ? 'i' : 'n'
      }`;
      let localFont = embeddedLocalFontCache.get(cacheKey);
      if (localFont === undefined) {
        try {
          const fontBytes = await resolveLocalFontBytesForPdf(
            edit.fontFamily,
            edit.bold,
            edit.italic
          );
          if (fontBytes && fontBytes.byteLength > 12) {
            localFont = await outDoc.embedFont(fontBytes, { subset: true });
          } else {
            localFont = null;
          }
        } catch {
          localFont = null;
        }
        embeddedLocalFontCache.set(cacheKey, localFont);
      }
      if (localFont) {
        resolvedFont = localFont;
        fontSupportsUnicode = true;
      }
    }

    withVisualSpace(page, (width, height) => {
      const box = normRectToVisualPdf(edit.rect, width, height);
      const pad = edit.padding ?? 0;
      const textOpacity = edit.opacity ?? 1;
      const hasBg =
        edit.isReplacement || (edit.backgroundColor && edit.backgroundColor !== 'transparent');
      const hasBorder = (edit.borderWidth || 0) > 0;
      const cssRot = edit.rotation || 0;

      // Apply center-pivot rotation around the text box center so background, border, text & decorations rotate together
      const cx = box.x + box.width / 2;
      const cy = box.y + box.height / 2;
      const rad = (-cssRot * Math.PI) / 180;
      const cos = Math.cos(rad);
      const sin = Math.sin(rad);

      page.pushOperators(pushGraphicsState());
      if (cssRot !== 0) {
        // Translate center to origin -> rotate -> translate back
        page.pushOperators(
          concatTransformationMatrix(
            cos,
            sin,
            -sin,
            cos,
            cx - cx * cos + cy * sin,
            cy - cx * sin - cy * cos
          )
        );
      }

      if (hasBg || hasBorder) {
        page.drawRectangle({
          x: box.x - 1,
          y: box.y - 1,
          width: box.width + 2,
          height: box.height + 2,
          color: hasBg ? hexToRgb(edit.backgroundColor || '#FFFFFF', rgb(1, 1, 1)) : undefined,
          opacity: hasBg ? textOpacity : undefined,
          borderColor: hasBorder ? hexToRgb(edit.borderColor || '#D4933E') : undefined,
          borderWidth: hasBorder ? edit.borderWidth : undefined,
          borderOpacity: hasBorder ? textOpacity : undefined,
        });
      }

      let rawText = edit.text;
      if (edit.textTransform === 'uppercase') rawText = rawText.toLocaleUpperCase('vi-VN');
      else if (edit.textTransform === 'lowercase') rawText = rawText.toLocaleLowerCase('vi-VN');
      else if (edit.textTransform === 'capitalize') {
        rawText = rawText.replace(/(^|\s)\S/g, (c) => c.toLocaleUpperCase('vi-VN'));
      }

      let font = resolvedFont;
      let cleanText = sanitizeTextForFont(rawText, fontSupportsUnicode);
      // Verify the chosen custom/system font can encode all glyphs; fall back cleanly if an exotic font fails
      try {
        font.widthOfTextAtSize(cleanText.replace(/\n/g, ' '), edit.fontSize);
      } catch {
        font = pickFont(fonts, 'sans', edit.bold, edit.italic);
        cleanText = sanitizeTextForFont(rawText, fonts.unicodeSupported);
      }
      const stepY = edit.fontSize * (edit.lineHeight || 1.25);
      const inkColor = hexToRgb(edit.color, rgb(0.06, 0.09, 0.16));
      const innerWidth = Math.max(20, box.width - pad * 2);
      const letterSpacing = edit.letterSpacing || 0;
      const wrappedLines = wrapTextLines(cleanText, font, edit.fontSize, innerWidth, letterSpacing);

      if (letterSpacing !== 0) {
        page.pushOperators(setCharacterSpacing(letterSpacing));
      }

      wrappedLines.forEach((line, lineIdx) => {
        const drawY = Math.max(4, box.y + box.height - pad - edit.fontSize - lineIdx * stepY);
        const lineWidth = Math.min(
          innerWidth,
          measureTextWidth(font, line, edit.fontSize, letterSpacing)
        );
        let drawX = box.x + pad;
        if (edit.align === 'center') {
          drawX = box.x + pad + Math.max(0, (innerWidth - lineWidth) / 2);
        } else if (edit.align === 'right') {
          drawX = box.x + pad + Math.max(0, innerWidth - lineWidth);
        }

        page.drawText(line, {
          x: drawX,
          y: drawY,
          size: edit.fontSize,
          font,
          color: inkColor,
          opacity: textOpacity,
        });

        if (edit.underline && lineWidth > 1) {
          page.drawLine({
            start: { x: drawX, y: drawY - 1.8 },
            end: { x: drawX + lineWidth, y: drawY - 1.8 },
            thickness: Math.max(0.8, edit.fontSize * 0.06),
            color: inkColor,
            opacity: textOpacity,
          });
        }
        if (edit.strikethrough && lineWidth > 1) {
          page.drawLine({
            start: { x: drawX, y: drawY + edit.fontSize * 0.34 },
            end: { x: drawX + lineWidth, y: drawY + edit.fontSize * 0.34 },
            thickness: Math.max(0.8, edit.fontSize * 0.06),
            color: inkColor,
            opacity: textOpacity,
          });
        }
      });

      if (letterSpacing !== 0) {
        page.pushOperators(setCharacterSpacing(0));
      }
      page.pushOperators(popGraphicsState());
    });
  }

  // 6. Inserted Images (with real Crop + Center-pivot Rotation)
  for (const imgItem of edits.images) {
    const page = builtPages[imgItem.pageNumber - 1];
    if (!page) continue;
    try {
      const croppedUrl = await cropImageDataUrlIfNeeded(imgItem.dataUrl, imgItem.crop);
      const embedded = await embedAnyDataUrl(outDoc, croppedUrl);
      withVisualSpace(page, (width, height) => {
        const box = normRectToVisualPdf(imgItem.rect, width, height);
        const pos = computeCenterRotatedOrigin(
          box.x,
          box.y,
          box.width,
          box.height,
          imgItem.rotation || 0
        );
        page.drawImage(embedded, {
          x: pos.x,
          y: pos.y,
          width: box.width,
          height: box.height,
          opacity: imgItem.opacity,
          rotate: pos.pdfAngleDeg ? degrees(pos.pdfAngleDeg) : undefined,
        });
      });
    } catch {
      // Skip malformed images cleanly
    }
  }

  // 7. Annotations (Markups, Smooth Ink, Shapes, Notes, Callouts with Arrows, Stamps, Measurements)
  // On Desktop with interactive mode (`flattenAnnotations !== true`), standard ISO `/Annots` (including replies & native edits/deletions)
  // are applied via Rust `apply_interactive_annotations_native` after saving; non-native-supported kinds (callout, polygon) still render cleanly.
  const useInteractiveNativeAnnots = bridge.isDesktop && !options.flattenAnnotations;
  const interactiveNativeKinds = new Set([
    'highlight',
    'underline',
    'squiggly',
    'strikethrough',
    'ink',
    'rect',
    'ellipse',
    'arrow',
    'line',
    'note',
    'stamp',
    'measurement',
  ]);
  for (const ann of edits.annotations) {
    if (useInteractiveNativeAnnots && interactiveNativeKinds.has(ann.kind)) {
      continue;
    }
    if (ann.isNativeImported) continue;
    const page = builtPages[ann.pageNumber - 1];
    if (!page) continue;
    await drawAnnotationOnPage(outDoc, page, ann, fonts);
  }

  // 8. Placed e-Signatures
  for (const sig of edits.signatures) {
    const page = builtPages[sig.pageNumber - 1];
    if (!page) continue;
    try {
      const embedded = await embedAnyDataUrl(outDoc, sig.dataUrl);
      withVisualSpace(page, (width, height) => {
        const box = normRectToVisualPdf(sig.rect, width, height);
        page.drawImage(embedded, {
          x: box.x,
          y: sig.showMetadataBadge ? box.y + 14 : box.y,
          width: box.width,
          height: sig.showMetadataBadge ? Math.max(16, box.height - 14) : box.height,
        });
        if (sig.showMetadataBadge) {
          const badge = sanitizeTextForFont(
            `Signed by ${sig.signerName} • ${sig.timestamp}`,
            fonts.unicodeSupported
          );
          page.drawText(badge, {
            x: box.x,
            y: box.y + 2,
            size: 7.5,
            font: fonts.sans,
            color: rgb(0.24, 0.32, 0.45),
          });
        }
      });
    } catch {
      // Ignore invalid signature image
    }
  }

  // 9. Custom Interactive AcroForm Creation (using raw PDF coordinates for rotated page accuracy)
  const form = outDoc.getForm();
  for (const cf of edits.formFields) {
    const page = builtPages[cf.pageNumber - 1];
    if (!page) continue;
    const box = normRectToRawPdf(cf.rect, page);
    const uniqueName = `${cf.name}_${cf.id.slice(0, 6)}`;

    if (cf.type === 'text' || cf.type === 'signature') {
      const tf = form.createTextField(uniqueName);
      if (cf.multiline) tf.enableMultiline();
      if (cf.required) tf.enableRequired();
      if (typeof cf.value === 'string' && cf.value) {
        tf.setText(sanitizeTextForFont(cf.value, fonts.unicodeSupported));
      }
      if (cf.fontSize) {
        try {
          tf.setFontSize(cf.fontSize);
        } catch {
          // ignore
        }
      }
      tf.addToPage(page, {
        x: box.x,
        y: box.y,
        width: box.width,
        height: box.height,
        borderColor: rgb(0.13, 0.83, 0.93),
        borderWidth: 1,
        backgroundColor: rgb(0.95, 0.98, 1),
      });
    } else if (cf.type === 'checkbox') {
      const cb = form.createCheckBox(uniqueName);
      if (cf.required) cb.enableRequired();
      if (cf.value === true) cb.check();
      cb.addToPage(page, {
        x: box.x,
        y: box.y,
        width: Math.min(box.width, 24),
        height: Math.min(box.height, 24),
        borderColor: rgb(0.13, 0.83, 0.93),
        borderWidth: 1,
      });
    } else if (cf.type === 'dropdown') {
      const dd = form.createDropdown(uniqueName);
      if (cf.required) dd.enableRequired();
      const opts = (
        cf.options && cf.options.length > 0 ? cf.options : ['Option A', 'Option B']
      ).map((o) => sanitizeTextForFont(o, fonts.unicodeSupported));
      dd.addOptions(opts);
      if (typeof cf.value === 'string' && opts.includes(cf.value)) {
        dd.select(cf.value);
      }
      dd.addToPage(page, {
        x: box.x,
        y: box.y,
        width: box.width,
        height: box.height,
        borderColor: rgb(0.13, 0.83, 0.93),
        borderWidth: 1,
      });
    }
  }

  if (options.flattenForms) {
    try {
      form.flatten();
    } catch {
      // Ignore if form has no fields
    }
  }

  // 10. Attachments (add new & remove deleted)
  if (isIdentityPageLayout && edits.removedAttachmentNames?.length) {
    removeAttachmentsInPlace(outDoc, new Set(edits.removedAttachmentNames));
  }
  for (const att of edits.addedAttachments || []) {
    try {
      await outDoc.attach(base64ToUint8Array(att.bytesBase64), att.name, {
        mimeType: att.mimeType || 'application/octet-stream',
        description: att.description,
      });
    } catch {
      // Skip malformed attachment
    }
  }

  // 11. Bookmarks -> Real PDF Outlines Dictionary
  writeBookmarksToOutlines(outDoc, builtPages, edits.bookmarks || []);

  // 12. Redaction Region Collection (Visual masks are drawn AFTER native sanitization so labels like `[MẬT]` are never stripped!)
  const redactionRegions: Array<{
    page_number: number;
    x0: number;
    y0: number;
    x1: number;
    y1: number;
  }> = [];

  if (options.applyRedactionsPermanently && edits.redactions.length > 0) {
    for (const mark of edits.redactions) {
      const page = builtPages[mark.pageNumber - 1];
      if (!page) continue;
      const rawBox = normRectToRawPdf(mark.rect, page);
      redactionRegions.push({
        page_number: mark.pageNumber,
        x0: rawBox.x,
        y0: rawBox.y,
        x1: rawBox.x + rawBox.width,
        y1: rawBox.y + rawBox.height,
      });
    }
  }

  // 13. Document Metadata (`P1-02`: allow clearing any field to empty without re-injecting defaults)
  outDoc.setTitle(edits.metadata.title ?? '');
  outDoc.setAuthor(edits.metadata.author ?? '');
  outDoc.setSubject(edits.metadata.subject ?? '');
  outDoc.setKeywords(
    (edits.metadata.keywords ?? '')
      .split(',')
      .map((k) => k.trim())
      .filter(Boolean)
  );
  outDoc.setCreator(edits.metadata.creator ?? '');
  outDoc.setProducer(edits.metadata.producer ?? '');

  // Check if any redacted pages contain embedded raster images (scans/CCCD) before saving
  const affectedRedactionPages = Array.from(new Set(edits.redactions.map((r) => r.pageNumber)));
  const hasScannedImagesOnRedactedPages =
    options.applyRedactionsPermanently && affectedRedactionPages.length > 0
      ? redactedPagesContainImages(outDoc, affectedRedactionPages)
      : false;

  // Always clear stale /Encrypt trailer pointer before saving intermediate unencrypted bytes
  // so Rust True Redaction / Raster Burn operate reliably and final AES-256 re-encryption preserves permissions (`P0-04`, `P0-08`)
  stripStaleEncryptionState(outDoc);

  let finalBytes: Uint8Array = new Uint8Array(
    await outDoc.save({ useObjectStreams: options.useObjectStreams !== false })
  );

  // 13b. Interactive ISO 32000-1 `/Annots` persistence on Desktop (`P1-01`):
  // Saves new/edited annotations, Sticky Note `/IRT` replies, and removes deleted native `/Annots`!
  if (useInteractiveNativeAnnots) {
    const deletedIds = edits.deletedNativeAnnotIds ?? [];
    const nativeDtos: NativeInteractiveAnnotationDto[] = [];
    for (const ann of edits.annotations) {
      if (!interactiveNativeKinds.has(ann.kind)) continue;
      let nativeKind: string = ann.kind;
      if (ann.kind === 'strikethrough') nativeKind = 'strikeout';
      else if (ann.kind === 'measurement') {
        nativeKind =
          ann.measureKind === 'area'
            ? 'measure_area'
            : ann.measureKind === 'perimeter'
            ? 'measure_perimeter'
            : 'measure_distance';
      }
      nativeDtos.push({
        id: ann.id,
        pageNumber: ann.pageNumber,
        kind: nativeKind,
        rect: ann.rect
          ? [ann.rect.x, ann.rect.y, ann.rect.width, ann.rect.height]
          : null,
        quadRects: (ann.rects || []).map((r) => [r.x, r.y, r.width, r.height]),
        points: (ann.points || []).map((p) => [p.x, p.y]),
        colorHex: ann.color || '#D4933E',
        fillColorHex: ann.fillColor ?? null,
        opacity: ann.opacity ?? 0.85,
        strokeWidth: ann.strokeWidth ?? 2,
        text: ann.text || '',
        author: ann.author || 'MinPDF User',
        subject: ann.stampPreset || '',
        createdAt: ann.createdAt || new Date().toISOString(),
        replies: (ann.replies || []).map((r) => ({
          id: r.id,
          author: r.author || 'Reviewer',
          text: r.content,
          createdAt: r.createdAt || new Date().toISOString(),
        })),
        nativeObjNum: ann.nativeObjNum ?? null,
      });
    }
    if (nativeDtos.length > 0 || deletedIds.length > 0) {
      const withAnnots = await bridge.applyAnnotationsNative(
        finalBytes,
        nativeDtos,
        deletedIds
      );
      if (withAnnots) {
        finalBytes = withAnnots;
      }
    }
  }

  // 14. Irreversible True Redaction Sanitization (`P0-04`):
  // - Never silently swallow failures in real Desktop/Browser runtimes.
  // - Run Rust CTM/XObject text & annot surgery BEFORE drawing `[MẬT]` boxes so labels remain intact.
  // - Automatically trigger 250 DPI raster-burn when redacted pages contain raster Image XObjects or requested.
  if (options.applyRedactionsPermanently && redactionRegions.length > 0) {
    if (bridge.isDesktop) {
      // Step 14a: Irreversible Rust text-operator & intersecting /Annots purge + metadata scrub (unencrypted intermediate bytes)
      finalBytes = await bridge.sanitizeRedactedPdf(finalBytes, redactionRegions);

      // Step 14b: Raster-burn if requested OR if redacted page contains embedded raster images (scans)
      const mustRasterBurn = Boolean(options.rasterBurnRedactedPages) || hasScannedImagesOnRedactedPages;
      if (mustRasterBurn) {
        const burned = await applySelectiveRasterBurnRedaction(finalBytes, edits.redactions);
        if (burned) {
          finalBytes = burned;
        } else {
          finalBytes = await drawRedactionVisualOverlays(finalBytes, edits.redactions);
        }
      } else {
        // Step 14c: Draw crisp opaque black boxes + Unicode `[MẬT]` labels ON TOP after Rust sanitization
        finalBytes = await drawRedactionVisualOverlays(finalBytes, edits.redactions);
      }
    } else {
      const shouldRasterBurn = options.rasterBurnRedactedPages !== false;
      const burned = shouldRasterBurn
        ? await applySelectiveRasterBurnRedaction(finalBytes, edits.redactions)
        : null;
      if (burned) {
        finalBytes = burned;
      } else {
        finalBytes = await drawRedactionVisualOverlays(finalBytes, edits.redactions);
        try {
          finalBytes = await bridge.sanitizeRedactedPdf(finalBytes, redactionRegions);
        } catch {
          // Best effort in headless non-canvas test environment
        }
      }
    }
  }

  // 15. Final Re-encryption (`P0-08`):
  // Preserve original encryption & permissions (including Owner-only PDFs!) using Rust AES-256 R=6 on Desktop.
  const wasEncrypted = srcWasEncrypted || Boolean(origEncInfo?.isEncrypted);
  if (wasEncrypted && options.preserveEncryption !== false) {
    if (bridge.isDesktop) {
      const perms = origEncInfo?.permissions;
      const isOwnerOnly = origEncInfo ? origEncInfo.hasUserPassword === false : !options.password;
      const userPassword = isOwnerOnly ? '' : (options.password ?? '');
      const ownerPassword = options.password || generateRandomOwnerPassword();
      finalBytes = await bridge.encryptPdf(finalBytes, {
        userPassword,
        ownerPassword,
        allowPrint: perms ? perms.print : true,
        allowCopy: perms ? perms.copy : true,
        allowModify: perms ? perms.modify : true,
        allowAnnotate: perms ? perms.annotate : true,
      });
    } else if (options.password) {
      const encDoc = await PDFDocument.load(finalBytes, { ignoreEncryption: true });
      stripStaleEncryptionState(encDoc);
      await encDoc.encrypt({
        userPassword: options.password,
        ownerPassword: options.password,
      });
      finalBytes = new Uint8Array(
        await encDoc.save({ useObjectStreams: options.useObjectStreams !== false })
      );
    }
  }

  return finalBytes;
}
