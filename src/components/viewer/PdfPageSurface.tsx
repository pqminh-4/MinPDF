import React, { useEffect, useMemo, useRef, useState } from 'react';
import * as pdfjsLib from 'pdfjs-dist';
import type { PDFDocumentProxy, TextItem } from 'pdfjs-dist/types/src/display/api';
import {
  extractPageFormFields,
  extractPageLinks,
  extractPageTextBlocks,
  type DetectedTextBlock,
  type NativeFormFieldOverlay,
  type PdfLinkOverlay,
} from '@/services/pdf/pdfRenderService';
import { getOrLoadExternalPdfProxy } from '@/services/pdf/externalProxyPool';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import { parsePageRange } from '@/services/pdf/pdfSerializer';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import type {
  OpenDocumentTab,
  PageDescriptor,
  SearchMatch,
} from '@/types/pdf';
import { PageInteractiveLayer } from '@/components/annotations/PageInteractiveLayer';

interface PdfPageSurfaceProps {
  tab: OpenDocumentTab;
  pdfDoc: PDFDocumentProxy | null;
  pageDesc: PageDescriptor;
  logicalPageNumber: number;
  isNearViewport: boolean;
  isReadOnlyPane?: boolean;
  pageMatches: SearchMatch[];
  activeMatchId?: string;
  onJumpToPage?: (page: number) => void;
}

export const PdfPageSurface: React.FC<PdfPageSurfaceProps> = ({
  tab,
  pdfDoc,
  pageDesc,
  logicalPageNumber,
  isNearViewport,
  isReadOnlyPane = false,
  pageMatches,
  activeMatchId,
  onJumpToPage,
}) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const textLayerRef = useRef<HTMLDivElement>(null);
  const surfaceRef = useRef<HTMLDivElement>(null);

  const paperTheme = useWorkspaceStore((s) => s.paperTheme);
  const mode = useWorkspaceStore((s) => s.mode);
  const activeTool = useWorkspaceStore((s) => s.activeTool);
  const setNativeFormValue = useWorkspaceStore((s) => s.setNativeFormValue);
  const pushUndoCheckpoint = useWorkspaceStore((s) => s.pushUndoCheckpoint);

  const [detectedBlocks, setDetectedBlocks] = useState<DetectedTextBlock[]>([]);
  const [nativeForms, setNativeForms] = useState<NativeFormFieldOverlay[]>([]);
  const [pageLinks, setPageLinks] = useState<PdfLinkOverlay[]>([]);

  const combinedRotationDelta = (((pageDesc.rotationDelta + (tab.viewRotation ?? 0)) % 360) + 360) % 360;

  const [renderedSize, setRenderedSize] = useState<{ w: number; h: number }>(() => {
    const isSwapped = combinedRotationDelta === 90 || combinedRotationDelta === 270;
    const baseW = isSwapped ? pageDesc.heightPt : pageDesc.widthPt;
    const baseH = isSwapped ? pageDesc.widthPt : pageDesc.heightPt;
    return { w: Math.round(baseW * tab.zoom), h: Math.round(baseH * tab.zoom) };
  });

  // Render PDF Canvas + Accurate PDF.js TextLayer when near viewport; release GPU backing buffer when evicted
  useEffect(() => {
    let cancelled = false;
    let renderTask: { cancel: () => void; promise: Promise<void> } | null = null;
    let textLayerTask: { cancel: () => void } | null = null;

    const isSwapped = combinedRotationDelta === 90 || combinedRotationDelta === 270;
    const fallbackW = Math.round((isSwapped ? pageDesc.heightPt : pageDesc.widthPt) * tab.zoom);
    const fallbackH = Math.round((isSwapped ? pageDesc.widthPt : pageDesc.heightPt) * tab.zoom);

    if (!isNearViewport) {
      setRenderedSize({ w: fallbackW, h: fallbackH });
      // Free GPU/RAM backing store for off-screen pages in large PDFs
      const canvas = canvasRef.current;
      if (canvas && (canvas.width > 0 || canvas.height > 0)) {
        canvas.width = 0;
        canvas.height = 0;
      }
      if (textLayerRef.current && textLayerRef.current.childNodes.length > 0) {
        textLayerRef.current.innerHTML = '';
      }
      return;
    }

    const renderPage = async () => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      let targetDoc: PDFDocumentProxy | null = pdfDoc;
      let targetPageIndex: number | null = pageDesc.sourcePageIndex;

      if (pageDesc.externalPdfBase64 && pageDesc.externalSourcePageIndex) {
        try {
          targetDoc = await getOrLoadExternalPdfProxy(tab.id, pageDesc.externalPdfBase64);
          targetPageIndex = pageDesc.externalSourcePageIndex;
        } catch {
          targetDoc = null;
          targetPageIndex = null;
        }
      }

      if (!targetDoc || targetPageIndex === null) {
        // Newly inserted blank page
        const dpr = Math.min(window.devicePixelRatio || 1, 2);
        canvas.width = Math.max(1, Math.round(fallbackW * dpr));
        canvas.height = Math.max(1, Math.round(fallbackH * dpr));
        canvas.style.width = `${fallbackW}px`;
        canvas.style.height = `${fallbackH}px`;
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, fallbackW, fallbackH);
        setRenderedSize({ w: fallbackW, h: fallbackH });
        setDetectedBlocks([]);
        setNativeForms([]);
        setPageLinks([]);
        if (textLayerRef.current) textLayerRef.current.innerHTML = '';
        return;
      }

      try {
        const page = await targetDoc.getPage(targetPageIndex);
        if (cancelled) return;

        const rotation = (((page.rotate + combinedRotationDelta) % 360) + 360) % 360;
        const viewport = page.getViewport({ scale: tab.zoom, rotation });
        const dpr = Math.min(window.devicePixelRatio || 1, 2);

        const cssW = Math.round(viewport.width);
        const cssH = Math.round(viewport.height);
        setRenderedSize({ w: cssW, h: cssH });

        canvas.width = Math.max(1, Math.round(viewport.width * dpr));
        canvas.height = Math.max(1, Math.round(viewport.height * dpr));
        canvas.style.width = `${cssW}px`;
        canvas.style.height = `${cssH}px`;

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, cssW, cssH);

        renderTask = page.render({ canvasContext: ctx, viewport });
        await renderTask.promise;
        if (cancelled) return;

        // Populate accurate transparent text layer using PDF.js official TextLayer when available
        const textDiv = textLayerRef.current;
        if (textDiv) {
          textDiv.innerHTML = '';
          textDiv.style.setProperty('--scale-factor', String(tab.zoom));
          const textContent = await page.getTextContent();
          if (cancelled) return;

          const PdfJsTextLayer = (
            pdfjsLib as unknown as {
              TextLayer?: new (opts: {
                textContentSource: unknown;
                container: HTMLElement;
                viewport: unknown;
              }) => { render: () => Promise<void>; cancel: () => void };
            }
          ).TextLayer;

          if (typeof PdfJsTextLayer === 'function') {
            try {
              const tl = new PdfJsTextLayer({
                textContentSource: textContent,
                container: textDiv,
                viewport,
              });
              textLayerTask = tl;
              await tl.render();
            } catch {
              // Fallback below if TextLayer fails
            }
          }

          if (textDiv.childNodes.length === 0 && !cancelled) {
            const frag = document.createDocumentFragment();
            for (const raw of textContent.items) {
              const item = raw as TextItem;
              if (!item.str) continue;
              const tx = pdfjsLib.Util.transform(viewport.transform, item.transform);
              const fontHeight = Math.hypot(tx[2], tx[3]) || 12;
              const angle = Math.atan2(tx[1], tx[0]);
              const span = document.createElement('span');
              span.textContent = item.str;
              span.style.left = `${tx[4]}px`;
              span.style.top = `${tx[5] - fontHeight * 0.86}px`;
              span.style.fontSize = `${fontHeight}px`;
              span.style.fontFamily = 'sans-serif';
              if (Math.abs(angle) > 0.01) {
                span.style.transform = `rotate(${angle}rad)`;
              }
              if (item.width > 0) {
                span.style.width = `${item.width * tab.zoom}px`;
              }
              frag.appendChild(span);
            }
            textDiv.appendChild(frag);
          }
        }

        // Load AcroForm widgets, PDF Links & grouped text blocks asynchronously
        const [forms, links, blocks] = await Promise.all([
          extractPageFormFields(targetDoc, targetPageIndex, combinedRotationDelta),
          extractPageLinks(targetDoc, targetPageIndex, combinedRotationDelta),
          extractPageTextBlocks(
            targetDoc,
            targetPageIndex,
            logicalPageNumber,
            combinedRotationDelta
          ),
        ]);
        if (!cancelled) {
          setNativeForms(forms);
          setPageLinks(links);
          setDetectedBlocks(blocks);
        }
      } catch (err) {
        if ((err as { name?: string })?.name !== 'RenderingCancelledException') {
          // Swallow cancellation cleanly
        }
      }
    };

    renderPage();
    return () => {
      cancelled = true;
      try {
        renderTask?.cancel();
        textLayerTask?.cancel();
      } catch {
        // ignore
      }
    };
  }, [
    combinedRotationDelta,
    isNearViewport,
    logicalPageNumber,
    pageDesc.externalPdfBase64,
    pageDesc.externalSourcePageIndex,
    pageDesc.heightPt,
    pageDesc.sourcePageIndex,
    pageDesc.widthPt,
    pdfDoc,
    tab.byteVersion,
    tab.id,
    tab.zoom,
  ]);

  const crop = tab.edits.crops[logicalPageNumber];
  const watermark = tab.edits.watermark;
  const headerFooter = tab.edits.headerFooter;
  const ocrLayer = tab.edits.ocrLayers[logicalPageNumber];
  const totalPages = tab.edits.pages.filter((p) => !p.deleted).length || tab.pageCount;

  const watermarkAppliesToThisPage = useMemo(() => {
    if (!watermark.enabled) return false;
    if (watermark.mode === 'text' && !watermark.text.trim()) return false;
    if (watermark.mode === 'image' && !watermark.imageDataUrl) return false;
    return parsePageRange(watermark.pageRange, totalPages).has(logicalPageNumber);
  }, [logicalPageNumber, totalPages, watermark]);

  const formatSlot = (tpl: string) => {
    const bates = `${headerFooter.batesPrefix}${String(
      headerFooter.batesStart + logicalPageNumber - 1
    ).padStart(headerFooter.batesDigits, '0')}`;
    return tpl
      .replace(/\{page\}/g, String(logicalPageNumber))
      .replace(/\{total\}/g, String(totalPages))
      .replace(/\{date\}/g, new Date().toLocaleDateString('vi-VN'))
      .replace(/\{bates\}/g, bates);
  };

  const allowTextSelection =
    !isReadOnlyPane &&
    (activeTool === 'select' ||
      activeTool === 'highlight' ||
      activeTool === 'underline' ||
      activeTool === 'squiggly' ||
      activeTool === 'strikethrough');

  const allowNativeFormInteraction =
    !isReadOnlyPane &&
    (activeTool === 'select' ||
      (mode === 'forms' && !activeTool.startsWith('form') && activeTool !== 'placeSignature'));

  const allowLinkClicks = !isReadOnlyPane && activeTool === 'select';
  const hfMarginPx = Math.max(8, Math.round((headerFooter.marginPt || 28) * tab.zoom * 0.65));
  const isRotatedQuarterTurn = combinedRotationDelta === 90 || combinedRotationDelta === 270;
  const visWidthPt = isRotatedQuarterTurn ? pageDesc.heightPt : pageDesc.widthPt;
  const visHeightPt = isRotatedQuarterTurn ? pageDesc.widthPt : pageDesc.heightPt;

  return (
    <div
      ref={surfaceRef}
      data-page-number={logicalPageNumber}
      className={`pdf-page-frame pdf-paper-${paperTheme} relative mx-auto bg-white rounded-[4px] overflow-visible shrink-0`}
      style={{
        width: `${renderedSize.w}px`,
        height: `${renderedSize.h}px`,
      }}
    >
      {/* Inner clipped layer keeps canvas, watermark & crop flush to page corners while interactive popovers can extend beyond edges */}
      <div className="absolute inset-0 rounded-[4px] overflow-hidden">
      {/* Layer 1: High-DPI PDF Render Canvas */}
      <canvas
        ref={canvasRef}
        className="pdf-render-canvas block w-full h-full pointer-events-none"
      />

      {/* Layer 2: Selectable Text Layer (Official PDF.js TextLayer + OCR Layer) */}
      <div
        ref={textLayerRef}
        className="minpdf-text-layer"
        style={{
          pointerEvents: allowTextSelection ? 'auto' : 'none',
          zIndex: allowTextSelection ? 12 : 4,
        }}
      />

      {/* Invisible selectable OCR words for scanned pages */}
      {ocrLayer && ocrLayer.words.length > 0 && (
        <div
          className="absolute inset-0 pointer-events-none"
          style={{ zIndex: 5 }}
          title="OCR Searchable Layer Active"
        >
          {ocrLayer.words.map((w, idx) => (
            <span
              key={idx}
              style={{
                position: 'absolute',
                left: `${w.bbox.x * 100}%`,
                top: `${w.bbox.y * 100}%`,
                width: `${w.bbox.width * 100}%`,
                height: `${w.bbox.height * 100}%`,
                color: 'transparent',
                fontSize: `${Math.max(8, w.bbox.height * renderedSize.h * 0.8)}px`,
                pointerEvents: allowTextSelection ? 'auto' : 'none',
                userSelect: 'text',
              }}
            >
              {w.text}{' '}
            </span>
          ))}
        </div>
      )}

      {/* Layer 2.5: Interactive PDF Link Annotations (External URLs + Internal GoTo Page Jumps) */}
      {allowLinkClicks && pageLinks.length > 0 && (
        <div className="absolute inset-0 pointer-events-none z-13">
          {pageLinks.map((lnk) =>
            lnk.url ? (
              <a
                key={lnk.id}
                href={lnk.url}
                target="_blank"
                rel="noopener noreferrer"
                title={lnk.url}
                onClick={(e) => {
                  const bridge = getPlatformBridge();
                  if (bridge.isDesktop && lnk.url) {
                    e.preventDefault();
                    void bridge.openExternalUrl(lnk.url);
                  }
                }}
                style={{
                  left: `${lnk.rect.x * 100}%`,
                  top: `${lnk.rect.y * 100}%`,
                  width: `${lnk.rect.width * 100}%`,
                  height: `${lnk.rect.height * 100}%`,
                }}
                className="absolute pointer-events-auto rounded-[2px] hover:bg-[var(--accent-primary-bg)] hover:ring-1 hover:ring-[var(--accent-primary)] cursor-pointer"
              />
            ) : (
              <button
                key={lnk.id}
                type="button"
                title={`Jump to page ${lnk.destPage}`}
                onClick={() => lnk.destPage && onJumpToPage?.(lnk.destPage)}
                style={{
                  left: `${lnk.rect.x * 100}%`,
                  top: `${lnk.rect.y * 100}%`,
                  width: `${lnk.rect.width * 100}%`,
                  height: `${lnk.rect.height * 100}%`,
                }}
                className="absolute pointer-events-auto rounded-[2px] hover:bg-[#3B82F6]/18 hover:ring-1 hover:ring-[#3B82F6]/60 transition cursor-pointer"
              />
            )
          )}
        </div>
      )}

      {/* Layer 3: Search Match Highlights */}
      {pageMatches.length > 0 && (
        <div className="absolute inset-0 pointer-events-none z-15">
          {pageMatches.map((m) =>
            m.rects.map((r, rIdx) => {
              const isCurrent = m.id === activeMatchId;
              return (
                <div
                  key={`${m.id}_${rIdx}`}
                  style={{
                    left: `${r.x * 100}%`,
                    top: `${r.y * 100}%`,
                    width: `${r.width * 100}%`,
                    height: `${r.height * 100}%`,
                  }}
                  className={`absolute rounded-[2px] ${
                    isCurrent
                      ? 'bg-amber-500/45 ring-2 ring-[var(--accent-primary)]'
                      : 'bg-amber-400/32 ring-1 ring-amber-400/55'
                  }`}
                />
              );
            })
          )}
        </div>
      )}

      {/* Layer 4: Live Interactive Native AcroForm Controls */}
      {nativeForms.length > 0 && (
        <div className="absolute inset-0 pointer-events-none z-18">
          {nativeForms.map((f) => {
            const currentVal =
              f.name in tab.edits.nativeFormValues ? tab.edits.nativeFormValues[f.name] : f.value;
            const style: React.CSSProperties = {
              position: 'absolute',
              left: `${f.rect.x * 100}%`,
              top: `${f.rect.y * 100}%`,
              width: `${f.rect.width * 100}%`,
              height: `${f.rect.height * 100}%`,
              pointerEvents: allowNativeFormInteraction ? 'auto' : 'none',
            };

            if (f.fieldType === 'Btn' && f.checkBox) {
              return (
                <label
                  key={f.id}
                  style={style}
                  className="flex items-center justify-center bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] rounded-[3px] cursor-pointer hover:brightness-110"
                >
                  <input
                    type="checkbox"
                    checked={Boolean(currentVal)}
                    disabled={isReadOnlyPane}
                    onChange={(e) => setNativeFormValue(f.name, e.target.checked, true)}
                    className="w-3.5 h-3.5 accent-[var(--accent-primary)]"
                  />
                </label>
              );
            }

            if (f.fieldType === 'Ch' && f.options?.length) {
              return (
                <select
                  key={f.id}
                  style={style}
                  value={String(currentVal || '')}
                  disabled={isReadOnlyPane}
                  onChange={(e) => setNativeFormValue(f.name, e.target.value, true)}
                  className="bg-amber-50/92 text-stone-900 text-xs px-1 border border-[var(--border-accent)] rounded-[3px] focus:outline-none focus:ring-2 focus:ring-[var(--accent-primary)]"
                >
                  {f.options.map((opt) => (
                    <option key={opt} value={opt}>
                      {opt}
                    </option>
                  ))}
                </select>
              );
            }

            if (f.multiLine) {
              return (
                <textarea
                  key={f.id}
                  style={style}
                  value={String(currentVal || '')}
                  readOnly={isReadOnlyPane}
                  onFocus={() => pushUndoCheckpoint()}
                  onChange={(e) => setNativeFormValue(f.name, e.target.value, false)}
                  className="bg-amber-50/90 text-stone-900 text-xs p-1 border border-[var(--border-accent)] rounded-[3px] resize-none focus:outline-none focus:ring-2 focus:ring-[var(--accent-primary)]"
                />
              );
            }

            return (
              <input
                key={f.id}
                type="text"
                style={style}
                value={String(currentVal || '')}
                readOnly={isReadOnlyPane}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => setNativeFormValue(f.name, e.target.value, false)}
                className="bg-amber-50/90 text-stone-900 text-xs px-1.5 border border-[var(--border-accent)] rounded-[3px] focus:outline-none focus:ring-2 focus:ring-[var(--accent-primary)]"
              />
            );
          })}
        </div>
      )}

      {/* Layer 5: Watermark (Text or Image, respecting pageRange & layer over/under) */}
      {watermarkAppliesToThisPage && (
        <div
          className="absolute inset-0 pointer-events-none overflow-hidden flex items-center justify-center z-14"
          style={{
            opacity: watermark.opacity,
            mixBlendMode: watermark.layer === 'under' ? 'multiply' : 'normal',
          }}
        >
          {watermark.mode === 'image' && watermark.imageDataUrl ? (
            watermark.tiled ? (
              <div className="grid grid-cols-3 gap-10 w-full h-full place-items-center p-6">
                {Array.from({ length: 9 }).map((_, idx) => (
                  <img
                    key={idx}
                    src={watermark.imageDataUrl}
                    alt=""
                    style={{
                      width: `${Math.round((watermark.imageScale ?? 0.42) * 55)}%`,
                      transform: `rotate(${watermark.rotation}deg)`,
                    }}
                    className="object-contain select-none"
                  />
                ))}
              </div>
            ) : (
              <img
                src={watermark.imageDataUrl}
                alt=""
                style={{
                  width: `${Math.round((watermark.imageScale ?? 0.42) * 100)}%`,
                  transform: `rotate(${watermark.rotation}deg)`,
                }}
                className="object-contain select-none"
              />
            )
          ) : watermark.tiled ? (
            <div className="grid grid-cols-3 gap-12 w-full h-full place-items-center">
              {Array.from({ length: 9 }).map((_, idx) => (
                <span
                  key={idx}
                  className="font-bold whitespace-nowrap select-none"
                  style={{
                    color: watermark.color,
                    fontSize: `${Math.max(12, watermark.fontSize * tab.zoom * 0.55)}px`,
                    transform: `rotate(${watermark.rotation}deg)`,
                  }}
                >
                  {watermark.text}
                </span>
              ))}
            </div>
          ) : (
            <span
              className="font-bold whitespace-nowrap select-none"
              style={{
                color: watermark.color,
                fontSize: `${Math.max(16, watermark.fontSize * tab.zoom)}px`,
                transform: `rotate(${watermark.rotation}deg)`,
              }}
            >
              {watermark.text}
            </span>
          )}
        </div>
      )}

      {/* Header / Footer Live Preview respecting configured marginPt */}
      {headerFooter.enabled && (
        <div
          className="absolute inset-0 pointer-events-none z-14 flex flex-col justify-between"
          style={{
            color: headerFooter.color,
            fontSize: `${Math.max(8, headerFooter.fontSize * tab.zoom)}px`,
            padding: `${hfMarginPx}px ${Math.max(14, hfMarginPx)}px`,
          }}
        >
          <div className="grid grid-cols-3 w-full">
            <span className="text-left">{formatSlot(headerFooter.headerLeft)}</span>
            <span className="text-center">{formatSlot(headerFooter.headerCenter)}</span>
            <span className="text-right">{formatSlot(headerFooter.headerRight)}</span>
          </div>
          <div className="grid grid-cols-3 w-full">
            <span className="text-left">{formatSlot(headerFooter.footerLeft)}</span>
            <span className="text-center">{formatSlot(headerFooter.footerCenter)}</span>
            <span className="text-right">{formatSlot(headerFooter.footerRight)}</span>
          </div>
        </div>
      )}

      {/* Crop Visual Mask Preview */}
      {crop && (
        <div
          className="absolute inset-0 pointer-events-none z-16"
          style={{
            borderTop: `${crop.top * renderedSize.h}px solid rgba(20, 18, 16, 0.72)`,
            borderBottom: `${crop.bottom * renderedSize.h}px solid rgba(20, 18, 16, 0.72)`,
            borderLeft: `${crop.left * renderedSize.w}px solid rgba(20, 18, 16, 0.72)`,
            borderRight: `${crop.right * renderedSize.w}px solid rgba(20, 18, 16, 0.72)`,
          }}
        />
      )}
      </div>

      {/* Layer 6: Interactive Overlays (outside overflow-hidden so floating toolbars & popovers are never clipped) */}
      <PageInteractiveLayer
        tab={tab}
        logicalPageNumber={logicalPageNumber}
        pageWidthPx={renderedSize.w}
        pageHeightPx={renderedSize.h}
        pageWidthPt={visWidthPt}
        pageHeightPt={visHeightPt}
        detectedBlocks={detectedBlocks}
        canvasRef={canvasRef}
        surfaceRef={surfaceRef}
        readOnly={isReadOnlyPane}
      />

      {/* Subtle Page Number Tag */}
      <div className="absolute bottom-2 right-2 z-20 px-2 py-0.5 rounded-full bg-[var(--surface-elevated)] border border-[var(--border-hairline)] text-[10px] font-mono text-[var(--chrome-secondary)] pointer-events-none shadow-sm">
        {logicalPageNumber}
      </div>
    </div>
  );
};
