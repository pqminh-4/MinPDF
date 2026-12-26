import { createWorker, type Worker } from 'tesseract.js';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import type { OcrPageResult, OcrWordBox, PageDescriptor } from '@/types/pdf';
import {
  getPlatformBridge,
  type WinRtOcrEnvInfo,
} from '@/services/platform/platformBridge';

export type OcrLanguageOption = 'vie+eng' | 'vie' | 'eng';

export type OcrEnginePreference = 'auto' | 'winrt' | 'tesseract';

export interface OcrProgressEvent {
  pageNumber: number;
  totalPages: number;
  status: string;
  progress: number; // 0..1
}

/**
 * Determines whether Windows WinRT OCR (`Windows.Media.Ocr`) has the exact language pack
 * needed for the user's selected OCR language without risking corrupted Vietnamese diacritics.
 */
export function canUseWinRtForLanguage(
  env: WinRtOcrEnvInfo,
  language: OcrLanguageOption
): boolean {
  if (!env.available) return false;
  if (language === 'eng') return env.hasEnglish || env.languages.length > 0;
  return env.hasVietnamese;
}

async function renderPageForOcr(
  pdfDoc: PDFDocumentProxy,
  desc: PageDescriptor,
  signal?: AbortSignal
): Promise<HTMLCanvasElement> {
  const page = await pdfDoc.getPage(desc.sourcePageIndex!);
  if (signal?.aborted) {
    throw new DOMException('OCR cancelled by user', 'AbortError');
  }
  const viewport = page.getViewport({
    scale: 2.2, // ~160 DPI crisp raster for accurate Vietnamese diacritics
    rotation: (((page.rotate + desc.rotationDelta) % 360) + 360) % 360,
  });

  const canvas = document.createElement('canvas');
  canvas.width = Math.round(viewport.width);
  canvas.height = Math.round(viewport.height);
  const ctx = canvas.getContext('2d')!;
  ctx.fillStyle = '#FFFFFF';
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  await page.render({ canvasContext: ctx, viewport }).promise;
  return canvas;
}

/**
 * Runs 100% Offline OCR on selected PDF pages.
 * - On Windows Desktop (`auto` or `winrt`), uses native `Windows.Media.Ocr` via Tauri IPC for
 *   near-instant hardware-accelerated recognition when the required language pack is installed.
 * - Automatically falls back to bundled offline Tesseract.js WASM (`/ocr/lang-data/vie+eng`)
 *   on Web/PWA, when `tesseract` is explicitly selected, or when Windows lacks a `vi-VN` pack.
 */
export async function runOcrOnPages(
  pdfDoc: PDFDocumentProxy,
  activePages: PageDescriptor[],
  targetPageNumbers: number[],
  language: OcrLanguageOption,
  onProgress?: (ev: OcrProgressEvent) => void,
  signal?: AbortSignal,
  enginePreference: OcrEnginePreference = 'auto'
): Promise<OcrPageResult[]> {
  if (signal?.aborted) {
    throw new DOMException('OCR cancelled by user', 'AbortError');
  }

  const bridge = getPlatformBridge();
  let useWinRt = false;
  if (bridge.isDesktop && enginePreference !== 'tesseract') {
    if (enginePreference === 'winrt') {
      useWinRt = true;
    } else {
      const env = await bridge.inspectWinRtOcrEnv();
      useWinRt = canUseWinRtForLanguage(env, language);
    }
  }

  const results: OcrPageResult[] = [];
  let currentStepIdx = 0;
  let tesseractWorker: Worker | null = null;

  const ensureTesseractWorker = async (): Promise<Worker> => {
    if (tesseractWorker) return tesseractWorker;
    const origin =
      typeof window !== 'undefined' && window.location?.origin ? window.location.origin : '';
    tesseractWorker = await createWorker(language, 1, {
      workerPath: `${origin}/ocr/worker.min.js`,
      corePath: `${origin}/ocr/core`,
      langPath: `${origin}/ocr/lang-data`,
      gzip: true,
      workerBlobURL: false,
      logger: (m) => {
        if (onProgress && typeof m.progress === 'number') {
          onProgress({
            pageNumber: Math.min(targetPageNumbers.length, currentStepIdx + 1),
            totalPages: targetPageNumbers.length,
            status: m.status || 'recognizing',
            progress: m.progress,
          });
        }
      },
    });
    return tesseractWorker;
  };

  const onAbort = () => {
    tesseractWorker?.terminate().catch(() => {});
  };
  signal?.addEventListener('abort', onAbort, { once: true });

  try {
    for (let idx = 0; idx < targetPageNumbers.length; idx++) {
      if (signal?.aborted) {
        throw new DOMException('OCR cancelled by user', 'AbortError');
      }
      currentStepIdx = idx;
      const logicalNum = targetPageNumbers[idx];
      const desc = activePages[logicalNum - 1];
      if (!desc || !desc.sourcePageIndex) continue;

      onProgress?.({
        pageNumber: idx + 1,
        totalPages: targetPageNumbers.length,
        status: `Rendering page ${logicalNum}...`,
        progress: 0.08,
      });

      const canvas = await renderPageForOcr(pdfDoc, desc, signal);
      if (signal?.aborted) {
        throw new DOMException('OCR cancelled by user', 'AbortError');
      }

      if (useWinRt) {
        try {
          onProgress?.({
            pageNumber: idx + 1,
            totalPages: targetPageNumbers.length,
            status: `Windows WinRT OCR page ${logicalNum}...`,
            progress: 0.45,
          });
          const ctx = canvas.getContext('2d')!;
          const imgData = ctx.getImageData(0, 0, canvas.width, canvas.height);
          const rgba = new Uint8Array(
            imgData.data.buffer,
            imgData.data.byteOffset,
            imgData.data.byteLength
          );
          const winrtRes = await bridge.recognizePageWinRtOcr(rgba, {
            pageNumber: logicalNum,
            width: canvas.width,
            height: canvas.height,
            language,
          });
          if (winrtRes) {
            const words: OcrWordBox[] = winrtRes.words.map((w) => ({
              text: w.text,
              confidence: Math.round(w.confidence),
              bbox: {
                x: w.rect.x,
                y: w.rect.y,
                width: w.rect.width,
                height: w.rect.height,
              },
            }));
            onProgress?.({
              pageNumber: idx + 1,
              totalPages: targetPageNumbers.length,
              status: `${winrtRes.engineName}`,
              progress: 1,
            });
            results.push({
              pageNumber: logicalNum,
              pageUid: desc.uid,
              text: winrtRes.text.trim(),
              words,
              language,
              confidence: words.length > 0 ? 95 : 0,
              engineName: winrtRes.engineName,
            });
            continue;
          }
        } catch (err) {
          if (enginePreference === 'winrt') {
            throw err;
          }
          // Seamless fallback in Auto mode when WinRT pack is missing or fails
          useWinRt = false;
        }
      }

      const worker = await ensureTesseractWorker();
      if (signal?.aborted) {
        throw new DOMException('OCR cancelled by user', 'AbortError');
      }

      const { data } = await worker.recognize(canvas);
      const words: OcrWordBox[] = (data.words || [])
        .filter((w) => w.text && w.text.trim().length > 0 && w.bbox)
        .map((w) => ({
          text: w.text.trim(),
          confidence: w.confidence || 0,
          bbox: {
            x: Math.max(0, w.bbox.x0 / canvas.width),
            y: Math.max(0, w.bbox.y0 / canvas.height),
            width: Math.max(0.005, (w.bbox.x1 - w.bbox.x0) / canvas.width),
            height: Math.max(0.008, (w.bbox.y1 - w.bbox.y0) / canvas.height),
          },
        }));

      results.push({
        pageNumber: logicalNum,
        pageUid: desc.uid,
        text: data.text.trim(),
        words,
        language,
        confidence: Math.round(data.confidence || 0),
        engineName: 'Tesseract.js WASM (Offline)',
      });
    }
  } finally {
    signal?.removeEventListener('abort', onAbort);
    if (tesseractWorker) {
      await (tesseractWorker as Worker).terminate().catch(() => {});
    }
  }

  return results;
}
