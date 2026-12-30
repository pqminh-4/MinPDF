import React, { useEffect, useRef, useState } from 'react';
import type { PDFDocumentProxy, RenderTask } from 'pdfjs-dist/types/src/display/api';
import { getOrLoadExternalPdfProxy } from '@/services/pdf/externalProxyPool';
import type { PageDescriptor } from '@/types/pdf';

interface LazyPdfThumbnailProps {
  tabId: string;
  pdfDoc: PDFDocumentProxy | null;
  pageDesc: PageDescriptor;
  targetWidth?: number;
  blankLabel?: string;
  className?: string;
}

/**
 * IntersectionObserver-virtualized PDF page thumbnail (`P1-06`):
 * - Only renders when near the scrollable viewport (`rootMargin: 280px`).
 * - Cancels in-flight PDF.js `renderTask` on scroll-away / prop change / unmount.
 * - Releases GPU/RAM canvas backing store (`width = height = 0`) when far off-screen.
 * - Supports blank pages AND inserted external PDF pages (`externalPdfBase64`) via shared pool.
 */
export const LazyPdfThumbnail: React.FC<LazyPdfThumbnailProps> = ({
  tabId,
  pdfDoc,
  pageDesc,
  targetWidth = 140,
  blankLabel = 'Blank',
  className = 'w-full h-auto rounded-lg bg-white shadow-sm block',
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const [inView, setInView] = useState(false);

  const dimsSwapped = Math.abs(pageDesc.rotationDelta) % 180 === 90;
  const wPt = dimsSwapped ? pageDesc.heightPt || 841.89 : pageDesc.widthPt || 595.28;
  const hPt = dimsSwapped ? pageDesc.widthPt || 595.28 : pageDesc.heightPt || 841.89;
  const aspectRatio = `${Math.max(1, Math.round(wPt))} / ${Math.max(1, Math.round(hPt))}`;

  useEffect(() => {
    const el = containerRef.current;
    if (!el || typeof IntersectionObserver === 'undefined') {
      setInView(true);
      return;
    }
    const observer = new IntersectionObserver(
      (entries) => {
        const entry = entries[0];
        if (entry) {
          setInView(entry.isIntersecting);
        }
      },
      { rootMargin: '280px 0px', threshold: 0.01 }
    );
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    const canvas = canvasRef.current;
    if (!inView) {
      if (canvas && (canvas.width > 0 || canvas.height > 0)) {
        canvas.width = 0;
        canvas.height = 0;
      }
      return;
    }

    let cancelled = false;
    let renderTask: RenderTask | null = null;

    const draw = async () => {
      if (!canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      let docToUse: PDFDocumentProxy | null = pdfDoc;
      let pageIndex: number | null = pageDesc.sourcePageIndex;

      if (pageDesc.externalPdfBase64 && pageDesc.externalSourcePageIndex) {
        try {
          docToUse = await getOrLoadExternalPdfProxy(tabId, pageDesc.externalPdfBase64);
          pageIndex = pageDesc.externalSourcePageIndex;
        } catch {
          docToUse = null;
        }
      }

      if (cancelled) return;

      if (!docToUse || pageIndex === null) {
        const bw = Math.round(targetWidth);
        const bh = Math.max(80, Math.round((targetWidth * hPt) / Math.max(wPt, 1)));
        canvas.width = bw;
        canvas.height = bh;
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, bw, bh);
        ctx.fillStyle = '#94A3B8';
        ctx.font = '11px sans-serif';
        ctx.textAlign = 'center';
        ctx.textBaseline = 'middle';
        ctx.fillText(blankLabel, bw / 2, bh / 2);
        return;
      }

      try {
        const page = await docToUse.getPage(pageIndex);
        if (cancelled) return;
        const rot = (((page.rotate + pageDesc.rotationDelta) % 360) + 360) % 360;
        const base = page.getViewport({ scale: 1, rotation: rot });
        const dpr = Math.min(window.devicePixelRatio || 1, 1.5);
        const vp = page.getViewport({
          scale: (targetWidth * dpr) / Math.max(base.width, 1),
          rotation: rot,
        });
        canvas.width = Math.max(1, Math.round(vp.width));
        canvas.height = Math.max(1, Math.round(vp.height));
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        renderTask = page.render({ canvasContext: ctx, viewport: vp });
        await renderTask.promise;
      } catch {
        // Ignore cancelled thumbnail render
      }
    };

    void draw();
    return () => {
      cancelled = true;
      try {
        renderTask?.cancel();
      } catch {
        // ignore cancel error
      }
    };
  }, [
    inView,
    tabId,
    pdfDoc,
    pageDesc.sourcePageIndex,
    pageDesc.externalPdfBase64,
    pageDesc.externalSourcePageIndex,
    pageDesc.rotationDelta,
    targetWidth,
    blankLabel,
    wPt,
    hPt,
  ]);

  return (
    <div
      ref={containerRef}
      style={{ aspectRatio }}
      className="w-full rounded-lg bg-white/90 overflow-hidden shadow-sm"
    >
      {inView && <canvas ref={canvasRef} className={className} />}
    </div>
  );
};
