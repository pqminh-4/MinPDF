import React, { useEffect, useMemo, useRef, useState } from 'react';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import { getOrLoadPdfProxy } from '@/services/pdf/documentActions';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import type { NormalizedRect, OpenDocumentTab } from '@/types/pdf';
import { PdfPageSurface } from './PdfPageSurface';
import { PdfContextMenu, type PdfContextMenuState } from './PdfContextMenu';

interface VirtualizedPdfViewportProps {
  tab: OpenDocumentTab;
  isSecondaryPane?: boolean;
  externalScrollRef?: React.RefObject<HTMLDivElement | null>;
  onScrollSync?: (scrollRatio: number) => void;
  jumpRequest?: { page: number; nonce: number } | null;
  onJumpToPage?: (page: number) => void;
}

export const VirtualizedPdfViewport: React.FC<VirtualizedPdfViewportProps> = ({
  tab,
  isSecondaryPane = false,
  externalScrollRef,
  onScrollSync,
  jumpRequest,
  onJumpToPage,
}) => {
  const internalRef = useRef<HTMLDivElement>(null);
  const containerRef = externalScrollRef || internalRef;

  const viewLayout = useWorkspaceStore((s) => s.viewLayout);
  const activeTool = useWorkspaceStore((s) => s.activeTool);
  const searchMatches = useWorkspaceStore((s) => s.searchMatches);
  const activeSearchMatchIndex = useWorkspaceStore((s) => s.activeSearchMatchIndex);
  const setCurrentPage = useWorkspaceStore((s) => s.setCurrentPage);
  const setZoom = useWorkspaceStore((s) => s.setZoom);

  const [pdfDoc, setPdfDoc] = useState<PDFDocumentProxy | null>(null);
  const [visiblePages, setVisiblePages] = useState<Set<number>>(new Set([1, 2, 3]));
  const intersectingPagesRef = useRef<Set<number>>(new Set([1]));

  const [panState, setPanState] = useState<{
    active: boolean;
    startX: number;
    startY: number;
    scrollLeft: number;
    scrollTop: number;
  } | null>(null);
  const [marquee, setMarquee] = useState<{
    startX: number;
    startY: number;
    currX: number;
    currY: number;
  } | null>(null);
  const [contextMenu, setContextMenu] = useState<PdfContextMenuState | null>(null);

  useEffect(() => {
    let alive = true;
    getOrLoadPdfProxy(tab)
      .then((doc) => {
        if (alive) setPdfDoc(doc);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [tab.id, tab.byteVersion]);

  const activePages = useMemo(
    () => tab.edits.pages.filter((p) => !p.deleted),
    [tab.edits.pages]
  );

  // Listen for Fit Width / Fit Page requests from FloatingZoomHud / CommandPalette
  useEffect(() => {
    if (isSecondaryPane) return;
    const onFitRequest = (ev: Event) => {
      const detail = (ev as CustomEvent<{ tabId: string; fit: 'width' | 'page' }>).detail;
      if (!detail || detail.tabId !== tab.id || !containerRef.current) return;
      const desc = activePages[tab.currentPage - 1] || activePages[0];
      if (!desc) return;
      const totalRot = (((desc.rotationDelta + (tab.viewRotation ?? 0)) % 360) + 360) % 360;
      const swapped = totalRot === 90 || totalRot === 270;
      const pageW = swapped ? desc.heightPt : desc.widthPt;
      const pageH = swapped ? desc.widthPt : desc.heightPt;
      const availW = Math.max(240, containerRef.current.clientWidth - 64);
      const availH = Math.max(240, containerRef.current.clientHeight - 110);
      if (detail.fit === 'width') {
        const cols = viewLayout === 'spread' ? 2 : 1;
        setZoom(tab.id, (availW / cols - (cols > 1 ? 24 : 0)) / Math.max(1, pageW));
      } else {
        setZoom(tab.id, Math.min(availW / Math.max(1, pageW), availH / Math.max(1, pageH)));
      }
    };
    window.addEventListener('minpdf-fit-zoom', onFitRequest);
    return () => window.removeEventListener('minpdf-fit-zoom', onFitRequest);
  }, [activePages, containerRef, isSecondaryPane, setZoom, tab.currentPage, tab.id, tab.viewRotation, viewLayout]);

  // Jump cleanly to requested page
  useEffect(() => {
    if (!jumpRequest || !containerRef.current) return;
    const pageEl = containerRef.current.querySelector(
      `[data-page-wrapper="${jumpRequest.page}"]`
    ) as HTMLElement | null;
    if (pageEl) {
      pageEl.scrollIntoView({ behavior: 'smooth', block: 'start' });
    }
    setCurrentPage(tab.id, jumpRequest.page);
  }, [jumpRequest, containerRef, setCurrentPage, tab.id]);

  const currentPageRef = useRef(tab.currentPage);
  useEffect(() => {
    currentPageRef.current = tab.currentPage;
  }, [tab.currentPage]);

  // True bounded virtualization: mounts ±2 overscan around intersecting pages and evicts far off-screen pages (`P1-07`: no tab.currentPage thrashing!)
  useEffect(() => {
    const root = containerRef.current;
    if (!root) return;
    intersectingPagesRef.current.clear();

    const observer = new IntersectionObserver(
      (entries) => {
        let bestPage = -1;
        let bestRatio = 0;

        for (const entry of entries) {
          const pNum = Number((entry.target as HTMLElement).dataset.pageWrapper);
          if (!pNum) continue;
          if (entry.isIntersecting) {
            intersectingPagesRef.current.add(pNum);
            if (entry.intersectionRatio > bestRatio) {
              bestRatio = entry.intersectionRatio;
              bestPage = pNum;
            }
          } else {
            intersectingPagesRef.current.delete(pNum);
          }
        }

        const nextVisible = new Set<number>();
        const anchors =
          intersectingPagesRef.current.size > 0
            ? Array.from(intersectingPagesRef.current)
            : [currentPageRef.current];

        for (const anchor of anchors) {
          for (let delta = -2; delta <= 2; delta++) {
            const candidate = anchor + delta;
            if (candidate >= 1 && candidate <= activePages.length) {
              nextVisible.add(candidate);
            }
          }
        }

        setVisiblePages((prev) => {
          if (prev.size === nextVisible.size) {
            let identical = true;
            for (const p of nextVisible) {
              if (!prev.has(p)) {
                identical = false;
                break;
              }
            }
            if (identical) return prev;
          }
          return nextVisible;
        });

        if (bestPage > 0 && !isSecondaryPane && viewLayout !== 'single' && bestPage !== currentPageRef.current) {
          setCurrentPage(tab.id, bestPage);
        }
      },
      { root, rootMargin: '420px 0px', threshold: [0.05, 0.35, 0.65] }
    );

    const nodes = root.querySelectorAll('[data-page-wrapper]');
    nodes.forEach((n) => observer.observe(n));

    return () => observer.disconnect();
  }, [activePages.length, containerRef, isSecondaryPane, setCurrentPage, tab.id, viewLayout]);

  // P2-06: Non-passive native wheel listener so Ctrl+Wheel zooms ONLY the PDF canvas without triggering WebView2 page zoom
  const zoomRef = useRef(tab.zoom);
  useEffect(() => {
    zoomRef.current = tab.zoom;
  }, [tab.zoom]);
  useEffect(() => {
    const el = containerRef.current;
    if (!el) return;
    const onNativeWheel = (e: WheelEvent) => {
      if (e.ctrlKey || e.metaKey) {
        e.preventDefault();
        const delta = e.deltaY < 0 ? 0.12 : -0.12;
        setZoom(tab.id, zoomRef.current + delta);
      }
    };
    el.addEventListener('wheel', onNativeWheel, { passive: false });
    return () => el.removeEventListener('wheel', onNativeWheel);
  }, [containerRef, setZoom, tab.id]);

  // Hand Pan & Marquee Zoom interactions
  const handleMouseDown = (e: React.MouseEvent) => {
    if (e.button !== 0) return;
    const el = containerRef.current;
    if (!el) return;

    if (activeTool === 'hand') {
      setPanState({
        active: true,
        startX: e.clientX,
        startY: e.clientY,
        scrollLeft: el.scrollLeft,
        scrollTop: el.scrollTop,
      });
    } else if (activeTool === 'marqueeZoom') {
      const rect = el.getBoundingClientRect();
      const x = e.clientX - rect.left + el.scrollLeft;
      const y = e.clientY - rect.top + el.scrollTop;
      setMarquee({ startX: x, startY: y, currX: x, currY: y });
    }
  };

  const handleMouseMove = (e: React.MouseEvent) => {
    const el = containerRef.current;
    if (!el) return;
    if (panState?.active) {
      el.scrollLeft = panState.scrollLeft - (e.clientX - panState.startX);
      el.scrollTop = panState.scrollTop - (e.clientY - panState.startY);
    } else if (marquee) {
      const rect = el.getBoundingClientRect();
      setMarquee({
        ...marquee,
        currX: e.clientX - rect.left + el.scrollLeft,
        currY: e.clientY - rect.top + el.scrollTop,
      });
    }
  };

  const handleMouseUp = () => {
    if (panState?.active) setPanState(null);
    if (marquee) {
      const el = containerRef.current;
      const boxW = Math.abs(marquee.currX - marquee.startX);
      const boxH = Math.abs(marquee.currY - marquee.startY);
      if (el && (boxW > 32 || boxH > 32)) {
        const oldZoom = tab.zoom;
        const factorW = boxW > 20 ? el.clientWidth / boxW : 2.5;
        const factorH = boxH > 20 ? el.clientHeight / boxH : 2.5;
        const factor = Math.min(3.0, Math.max(1.15, Math.min(factorW, factorH)));
        const nextZoom = Math.max(0.25, Math.min(6.0, Math.round(oldZoom * factor * 100) / 100));
        const actualRatio = nextZoom / Math.max(0.01, oldZoom);
        const centerX = (marquee.startX + marquee.currX) / 2;
        const centerY = (marquee.startY + marquee.currY) / 2;

        setZoom(tab.id, nextZoom);
        requestAnimationFrame(() => {
          requestAnimationFrame(() => {
            if (!containerRef.current) return;
            containerRef.current.scrollTo({
              left: Math.max(0, centerX * actualRatio - containerRef.current.clientWidth / 2),
              top: Math.max(0, centerY * actualRatio - containerRef.current.clientHeight / 2),
              behavior: 'smooth',
            });
          });
        });
      }
      setMarquee(null);
    }
  };

  const handleScroll = () => {
    const el = containerRef.current;
    if (!el || !onScrollSync) return;
    const maxScroll = Math.max(1, el.scrollHeight - el.clientHeight);
    onScrollSync(el.scrollTop / maxScroll);
  };

  const activeMatch = searchMatches[activeSearchMatchIndex];

  const displayedItems = useMemo(() => {
    const list = activePages.map((desc, idx) => ({ desc, logicalPage: idx + 1 }));
    if (viewLayout === 'single') {
      return list.filter((i) => i.logicalPage === tab.currentPage);
    }
    return list;
  }, [activePages, tab.currentPage, viewLayout]);

  const handleContextMenu = (e: React.MouseEvent) => {
    if (isSecondaryPane) return;
    const target = e.target as HTMLElement | null;
    if (
      target &&
      (target.tagName === 'INPUT' ||
        target.tagName === 'TEXTAREA' ||
        target.tagName === 'SELECT' ||
        target.isContentEditable)
    ) {
      return;
    }
    const pageFrame = target?.closest('[data-page-number]') as HTMLElement | null;
    const pageNumber = pageFrame ? Number(pageFrame.dataset.pageNumber) || tab.currentPage : tab.currentPage;
    e.preventDefault();

    let normPoint = { x: 0.25, y: 0.25 };
    const selectionRects: NormalizedRect[] = [];
    let selectedText = '';

    if (pageFrame) {
      const box = pageFrame.getBoundingClientRect();
      if (box.width > 0 && box.height > 0) {
        normPoint = {
          x: Math.max(0, Math.min(1, (e.clientX - box.left) / box.width)),
          y: Math.max(0, Math.min(1, (e.clientY - box.top) / box.height)),
        };
        const sel = window.getSelection();
        if (sel && !sel.isCollapsed && sel.rangeCount > 0) {
          const text = sel.toString().trim();
          if (text) {
            selectedText = text;
            const range = sel.getRangeAt(0);
            for (const cr of Array.from(range.getClientRects())) {
              if (cr.width < 2 || cr.height < 2) continue;
              const x = (cr.left - box.left) / box.width;
              const y = (cr.top - box.top) / box.height;
              const width = cr.width / box.width;
              const height = cr.height / box.height;
              if (x + width > 0 && x < 1 && y + height > 0 && y < 1) {
                selectionRects.push({
                  x: Math.max(0, x),
                  y: Math.max(0, y),
                  width: Math.min(1 - Math.max(0, x), width),
                  height: Math.min(1 - Math.max(0, y), height),
                });
              }
            }
          }
        }
      }
    }

    setContextMenu({
      x: e.clientX,
      y: e.clientY,
      pageNumber,
      selectedText,
      selectionRects,
      normPoint,
    });
  };

  return (
    <div
      ref={containerRef}
      onMouseDown={handleMouseDown}
      onMouseMove={handleMouseMove}
      onMouseUp={handleMouseUp}
      onMouseLeave={handleMouseUp}
      onScroll={handleScroll}
      onContextMenu={handleContextMenu}
      className={`relative flex-1 h-full overflow-auto px-6 pt-5 pb-28 ${
        activeTool === 'hand'
          ? panState?.active
            ? 'cursor-grabbing'
            : 'cursor-grab'
          : activeTool === 'marqueeZoom'
          ? 'cursor-zoom-in'
          : ''
      }`}
    >
      <div
        className={
          viewLayout === 'spread'
            ? 'grid grid-cols-1 xl:grid-cols-2 gap-6 justify-items-center max-w-[1680px] mx-auto w-fit min-w-full'
            : 'flex flex-col items-center gap-6 w-fit min-w-full'
        }
      >
        {displayedItems.map(({ desc, logicalPage }) => {
          const isNear =
            viewLayout === 'single' ||
            visiblePages.has(logicalPage) ||
            Math.abs(logicalPage - tab.currentPage) <= 1;
          const pageMatches = isSecondaryPane
            ? []
            : searchMatches.filter((m) => m.pageNumber === logicalPage);

          return (
            <div key={desc.uid} data-page-wrapper={logicalPage} className="flex justify-center">
              <PdfPageSurface
                tab={tab}
                pdfDoc={pdfDoc}
                pageDesc={desc}
                logicalPageNumber={logicalPage}
                isNearViewport={isNear}
                isReadOnlyPane={isSecondaryPane}
                pageMatches={pageMatches}
                activeMatchId={activeMatch?.id}
                onJumpToPage={onJumpToPage}
              />
            </div>
          );
        })}
      </div>

      {/* Marquee Zoom Selection Overlay */}
      {marquee && (
        <div
          className="absolute pointer-events-none border-2 border-[var(--accent-primary)] bg-[var(--accent-primary-bg)] rounded-lg z-40"
          style={{
            left: Math.min(marquee.startX, marquee.currX),
            top: Math.min(marquee.startY, marquee.currY),
            width: Math.abs(marquee.currX - marquee.startX),
            height: Math.abs(marquee.currY - marquee.startY),
          }}
        />
      )}

      {/* P1-13: Right-click Contextual Menu */}
      {!isSecondaryPane && (
        <PdfContextMenu
          menu={contextMenu}
          tab={tab}
          onClose={() => setContextMenu(null)}
        />
      )}
    </div>
  );
};
