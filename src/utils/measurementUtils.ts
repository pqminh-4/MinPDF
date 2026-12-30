import type { MeasureUnit, NormalizedPoint } from '@/types/pdf';

/** Converts a physical PDF-point distance to the selected measurement unit */
export function pointsToUnit(points: number, unit: MeasureUnit, customScaleRatio = 1): number {
  const scaledPt = points * customScaleRatio;
  switch (unit) {
    case 'pt':
      return scaledPt;
    case 'in':
      return scaledPt / 72;
    case 'mm':
      return (scaledPt / 72) * 25.4;
    case 'cm':
      return (scaledPt / 72) * 2.54;
    case 'm':
      return (scaledPt / 72) * 0.0254;
  }
}

export function computePolylineLengthPt(
  points: NormalizedPoint[],
  pageWidthPt: number,
  pageHeightPt: number
): number {
  if (points.length < 2) return 0;
  let total = 0;
  for (let i = 1; i < points.length; i++) {
    const dx = (points[i].x - points[i - 1].x) * pageWidthPt;
    const dy = (points[i].y - points[i - 1].y) * pageHeightPt;
    total += Math.hypot(dx, dy);
  }
  return total;
}

/** Shoelace formula for polygon area in square PDF points */
export function computePolygonAreaPt2(
  points: NormalizedPoint[],
  pageWidthPt: number,
  pageHeightPt: number
): number {
  if (points.length < 3) return 0;
  let sum = 0;
  for (let i = 0; i < points.length; i++) {
    const a = points[i];
    const b = points[(i + 1) % points.length];
    const ax = a.x * pageWidthPt;
    const ay = a.y * pageHeightPt;
    const bx = b.x * pageWidthPt;
    const by = b.y * pageHeightPt;
    sum += ax * by - bx * ay;
  }
  return Math.abs(sum) * 0.5;
}

export function formatMeasurementLabel(
  kind: 'distance' | 'perimeter' | 'area',
  points: NormalizedPoint[],
  pageWidthPt: number,
  pageHeightPt: number,
  unit: MeasureUnit,
  scaleMultiplier = 1
): { value: number; formatted: string } {
  if (kind === 'area') {
    const pt2 = computePolygonAreaPt2(points, pageWidthPt, pageHeightPt);
    const linearFactor = pointsToUnit(1, unit, scaleMultiplier);
    const val = pt2 * linearFactor * linearFactor;
    return { value: val, formatted: `${val.toFixed(2)} ${unit}²` };
  }
  const lenPt = computePolylineLengthPt(points, pageWidthPt, pageHeightPt);
  const val = pointsToUnit(lenPt, unit, scaleMultiplier);
  return { value: val, formatted: `${val.toFixed(2)} ${unit}` };
}

/** Converts normalized ink points into a smooth quadratic Bezier SVG path in pixel space */
export function pointsToSmoothSvgPath(
  points: NormalizedPoint[],
  widthPx: number,
  heightPx: number
): string {
  if (points.length === 0) return '';
  if (points.length === 1) {
    const x = points[0].x * widthPx;
    const y = points[0].y * heightPx;
    return `M ${x.toFixed(1)} ${y.toFixed(1)} L ${(x + 0.5).toFixed(1)} ${(y + 0.5).toFixed(1)}`;
  }

  let d = `M ${(points[0].x * widthPx).toFixed(1)} ${(points[0].y * heightPx).toFixed(1)}`;
  for (let i = 1; i < points.length - 1; i++) {
    const x1 = points[i].x * widthPx;
    const y1 = points[i].y * heightPx;
    const x2 = points[i + 1].x * widthPx;
    const y2 = points[i + 1].y * heightPx;
    const midX = (x1 + x2) / 2;
    const midY = (y1 + y2) / 2;
    d += ` Q ${x1.toFixed(1)} ${y1.toFixed(1)} ${midX.toFixed(1)} ${midY.toFixed(1)}`;
  }
  const last = points[points.length - 1];
  d += ` L ${(last.x * widthPx).toFixed(1)} ${(last.y * heightPx).toFixed(1)}`;
  return d;
}

/** Samples corner pixels around a normalized rectangle on the PDF canvas to detect paper background color */
export function sampleBackgroundHexFromCanvas(
  canvas: HTMLCanvasElement | null,
  normX: number,
  normY: number
): string {
  if (!canvas || canvas.width === 0 || canvas.height === 0) return '#FFFFFF';
  const ctx = canvas.getContext('2d');
  if (!ctx) return '#FFFFFF';
  try {
    const px = Math.max(0, Math.min(canvas.width - 1, Math.round(normX * canvas.width)));
    const py = Math.max(0, Math.min(canvas.height - 1, Math.round(normY * canvas.height)));
    const data = ctx.getImageData(px, py, 1, 1).data;
    const toHex = (v: number) => v.toString(16).padStart(2, '0');
    return `#${toHex(data[0])}${toHex(data[1])}${toHex(data[2])}`;
  } catch {
    return '#FFFFFF';
  }
}

/**
 * Samples pixels inside a detected PDF text block and returns the foreground ink color
 * that contrasts most strongly with the sampled background color (e.g., white text on dark banners
 * or navy/cyan headings).
 */
export function sampleTextForegroundHexFromCanvas(
  canvas: HTMLCanvasElement | null,
  rect: { x: number; y: number; width: number; height: number },
  bgHex: string
): string {
  if (!canvas || canvas.width === 0 || canvas.height === 0) return '#0F172A';
  const ctx = canvas.getContext('2d');
  if (!ctx) return '#0F172A';
  try {
    const clean = bgHex.replace('#', '');
    const parsedR = parseInt(clean.slice(0, 2), 16);
    const parsedG = parseInt(clean.slice(2, 4), 16);
    const parsedB = parseInt(clean.slice(4, 6), 16);
    const bgR = Number.isNaN(parsedR) ? 255 : parsedR;
    const bgG = Number.isNaN(parsedG) ? 255 : parsedG;
    const bgB = Number.isNaN(parsedB) ? 255 : parsedB;

    const x0 = Math.max(0, Math.floor(rect.x * canvas.width));
    const y0 = Math.max(0, Math.floor(rect.y * canvas.height));
    const w = Math.max(2, Math.min(canvas.width - x0, Math.ceil(rect.width * canvas.width)));
    const h = Math.max(2, Math.min(canvas.height - y0, Math.ceil(rect.height * canvas.height)));

    const data = ctx.getImageData(x0, y0, w, h).data;
    let bestDist = 0;
    let bestR = bgR > 128 ? 15 : 241;
    let bestG = bgG > 128 ? 23 : 245;
    let bestB = bgB > 128 ? 42 : 249;

    const stride = Math.max(1, Math.floor((w * h) / 600));
    for (let p = 0; p < w * h; p += stride) {
      const idx = p * 4;
      const r = data[idx];
      const g = data[idx + 1];
      const b = data[idx + 2];
      const dist = Math.hypot(r - bgR, g - bgG, b - bgB);
      if (dist > bestDist) {
        bestDist = dist;
        bestR = r;
        bestG = g;
        bestB = b;
      }
    }

    if (bestDist < 40) {
      return bgR * 0.299 + bgG * 0.587 + bgB * 0.114 > 128 ? '#0F172A' : '#F1F5F9';
    }
    const toHex = (v: number) => v.toString(16).padStart(2, '0');
    return `#${toHex(bestR)}${toHex(bestG)}${toHex(bestB)}`;
  } catch {
    return '#0F172A';
  }
}

export function applyTextTransform(
  text: string,
  transform?: 'none' | 'uppercase' | 'lowercase' | 'capitalize'
): string {
  if (!transform || transform === 'none') return text;
  if (transform === 'uppercase') return text.toLocaleUpperCase('vi-VN');
  if (transform === 'lowercase') return text.toLocaleLowerCase('vi-VN');
  return text.replace(/(^|\s)\S/g, (c) => c.toLocaleUpperCase('vi-VN'));
}

/**
 * Strips light/white paper background from a photographed signature image on an offscreen canvas
 * so it overlays cleanly with transparent alpha onto any PDF document.
 */
export function removeWhiteBackgroundFromImageData(
  imageData: ImageData,
  luminanceThreshold = 225
): ImageData {
  const { data } = imageData;
  for (let i = 0; i < data.length; i += 4) {
    const r = data[i];
    const g = data[i + 1];
    const b = data[i + 2];
    const lum = 0.299 * r + 0.587 * g + 0.114 * b;
    if (lum >= luminanceThreshold) {
      data[i + 3] = 0;
    } else if (lum >= luminanceThreshold - 35) {
      const ratio = (luminanceThreshold - lum) / 35;
      data[i + 3] = Math.round(data[i + 3] * ratio);
    }
  }
  return imageData;
}
