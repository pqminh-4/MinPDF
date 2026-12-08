import { createWorker } from 'tesseract.js';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import type { OcrPageResult, OcrWordBox, PageDescriptor } from '@/types/pdf';

export type OcrLanguageOption = 'vie+eng' | 'vie' | 'eng';

export interface OcrProgressEvent {
  pageNumber: number;
  totalPages: number;
  status: string;
  progress: number; // 0..1
}

/**
 * Runs 100% Offline OCR using locally bundled Tesseract.js worker, WASM/SIMD-LSTM core,
 * and pre-packaged `vie.traineddata.gz` + `eng.traineddata.gz` in `/ocr/`.
 * Supports cancellation via `AbortSignal`.
 */
export async function runOcrOnPages(
  pdfDoc: PDFDocumentProxy,
  activePages: PageDescriptor[],
  targetPageNumbers: number[],
  language: OcrLanguageOption,
  onProgress?: (ev: OcrProgressEvent) => void,
  signal?: AbortSignal
): Promise<OcrPageResult[]> {
  if (signal?.aborted) {
    throw new DOMException('OCR cancelled by user', 'AbortError');
  }

  const results: OcrPageResult[] = [];
  let currentStepIdx = 0;

  const origin = typeof window !== 'undefined' && window.location?.origin ? window.location.origin : '';
  const worker = await createWorker(language, 1, {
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

  const onAbort = () => {
    worker.terminate().catch(() => {});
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
        progress: 0.05,
      });

      const page = await pdfDoc.getPage(desc.sourcePageIndex);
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
      });
    }
  } finally {
    signal?.removeEventListener('abort', onAbort);
    await worker.terminate().catch(() => {});
  }

  return results;
}
