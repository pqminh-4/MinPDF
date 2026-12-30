import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import {
  ChevronLeft,
  ChevronRight,
  Clock,
  Eraser,
  Grid,
  MonitorOff,
  Pause,
  PenTool,
  Play,
  Pointer,
  Repeat,
  Sparkles,
  Square,
  X,
} from 'lucide-react';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import { getOrLoadPdfProxy } from '@/services/pdf/documentActions';
import { getOrLoadExternalPdfProxy } from '@/services/pdf/externalProxyPool';
import { parsePageRange } from '@/services/pdf/pdfSerializer';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import type { OpenDocumentTab } from '@/types/pdf';
import { applyTextTransform, pointsToSmoothSvgPath } from '@/utils/measurementUtils';
import {
  ensureFontLoadedForDisplay,
  resolveCssFontFamily,
} from '@/services/fonts/fontRegistryService';
import { LazyPdfThumbnail } from '@/components/common/LazyPdfThumbnail';

type TransitionKind = 'fade' | 'slide' | 'zoom' | 'none';
type ScreenBlankMode = 'none' | 'black' | 'white';
type PresenterPointerTool = 'laser' | 'pen' | 'none';

interface LiveStroke {
  id: string;
  color: string;
  points: Array<{ x: number; y: number }>;
}

interface PresentationStageProps {
  tab: OpenDocumentTab;
  onExit: () => void;
}

/** P1-14: Isolated stopwatch component so the main PresentationStage does NOT re-render every 1 second */
const PresentationClock: React.FC = () => {
  const [elapsedSec, setElapsedSec] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setElapsedSec((s) => s + 1), 1000);
    return () => window.clearInterval(id);
  }, []);
  const m = Math.floor(elapsedSec / 60);
  const s = elapsedSec % 60;
  return (
    <div className="hidden xl:flex items-center gap-1 px-2 text-xs font-mono text-[var(--chrome-secondary)]">
      <Clock className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
      <span>
        {String(m).padStart(2, '0')}:{String(s).padStart(2, '0')}
      </span>
    </div>
  );
};

export const PresentationStage: React.FC<PresentationStageProps> = ({ tab, onExit }) => {
  const { lang } = useTranslation();
  const paperTheme = useWorkspaceStore((s) => s.paperTheme);
  const setCurrentPage = useWorkspaceStore((s) => s.setCurrentPage);

  const activePages = useMemo(
    () => tab.edits.pages.filter((p) => !p.deleted),
    [tab.edits.pages]
  );
  const totalSlides = Math.max(1, activePages.length);

  const [slideIdx, setSlideIdx] = useState<number>(() =>
    Math.max(0, Math.min(totalSlides - 1, tab.currentPage - 1))
  );
  const [direction, setDirection] = useState<1 | -1>(1);
  const [transition, setTransition] = useState<TransitionKind>('fade');
  const [animPhase, setAnimPhase] = useState<'enter' | 'idle'>('idle');
  const [pdfDoc, setPdfDoc] = useState<PDFDocumentProxy | null>(null);
  const [viewportSize, setViewportSize] = useState({
    w: typeof window !== 'undefined' ? window.innerWidth : 1440,
    h: typeof window !== 'undefined' ? window.innerHeight : 900,
  });
  const [slidePx, setSlidePx] = useState({ w: 800, h: 600 });

  // Presenter Tools
  const [pointerTool, setPointerTool] = useState<PresenterPointerTool>('laser');
  const [laserColor, setLaserColor] = useState<'#D4933E' | '#F43F5E'>('#D4933E');
  const [penColor, setPenColor] = useState('#D4933E');
  const [laserPos, setLaserPos] = useState<{ x: number; y: number } | null>(null);
  const [laserTrail, setLaserTrail] = useState<Array<{ x: number; y: number }>>([]);
  const [strokesBySlide, setStrokesBySlide] = useState<Record<number, LiveStroke[]>>({});
  const [activeStroke, setActiveStroke] = useState<LiveStroke | null>(null);

  // Auto-play
  const [autoPlay, setAutoPlay] = useState(false);
  const [autoPlaySeconds, setAutoPlaySeconds] = useState(5);
  const [loopSlides, setLoopSlides] = useState(true);
  const [autoProgress, setAutoProgress] = useState(0);

  // Overlays
  const [blankMode, setBlankMode] = useState<ScreenBlankMode>('none');
  const [gridOpen, setGridOpen] = useState(false);
  const [hudVisible, setHudVisible] = useState(true);

  const canvasRef = useRef<HTMLCanvasElement>(null);
  const slideFrameRef = useRef<HTMLDivElement>(null);
  const hideHudTimerRef = useRef<number | null>(null);

  // Request genuine OS / Browser fullscreen on mount and clean up on unmount
  useEffect(() => {
    const bridge = getPlatformBridge();
    bridge.windowSetFullscreen(true);

    const handleFsChange = () => {
      // Keep viewport dimensions synced when browser enters/exits native fullscreen
      setViewportSize({ w: window.innerWidth, h: window.innerHeight });
    };
    document.addEventListener('fullscreenchange', handleFsChange);
    return () => {
      document.removeEventListener('fullscreenchange', handleFsChange);
      bridge.windowSetFullscreen(false);
    };
  }, []);

  // Track window resize for true auto-fit slide scaling
  useEffect(() => {
    const onResize = () => setViewportSize({ w: window.innerWidth, h: window.innerHeight });
    window.addEventListener('resize', onResize);
    return () => window.removeEventListener('resize', onResize);
  }, []);

  // Load PDF document proxy
  useEffect(() => {
    let alive = true;
    getOrLoadPdfProxy(tab)
      .then((doc) => alive && setPdfDoc(doc))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [tab]);

  const goToSlide = useCallback(
    (nextIdx: number) => {
      const clamped = Math.max(0, Math.min(totalSlides - 1, nextIdx));
      if (clamped === slideIdx) return;
      setDirection(clamped > slideIdx ? 1 : -1);
      setAnimPhase('enter');
      setSlideIdx(clamped);
      setCurrentPage(tab.id, clamped + 1);
      setBlankMode('none');
      setAutoProgress(0);
      requestAnimationFrame(() => {
        requestAnimationFrame(() => setAnimPhase('idle'));
      });
    },
    [setCurrentPage, slideIdx, tab.id, totalSlides]
  );

  const nextSlide = useCallback(() => {
    if (slideIdx < totalSlides - 1) {
      goToSlide(slideIdx + 1);
    } else if (loopSlides) {
      goToSlide(0);
    } else {
      setAutoPlay(false);
    }
  }, [goToSlide, loopSlides, slideIdx, totalSlides]);

  const prevSlide = useCallback(() => {
    if (slideIdx > 0) goToSlide(slideIdx - 1);
    else if (loopSlides) goToSlide(totalSlides - 1);
  }, [goToSlide, loopSlides, slideIdx, totalSlides]);

  // Auto-play timer with smooth progress bar
  useEffect(() => {
    if (!autoPlay || gridOpen || blankMode !== 'none') {
      setAutoProgress(0);
      return;
    }
    const stepMs = 50;
    const totalMs = autoPlaySeconds * 1000;
    let elapsed = 0;
    const id = window.setInterval(() => {
      elapsed += stepMs;
      setAutoProgress(Math.min(1, elapsed / totalMs));
      if (elapsed >= totalMs) {
        elapsed = 0;
        nextSlide();
      }
    }, stepMs);
    return () => window.clearInterval(id);
  }, [autoPlay, autoPlaySeconds, blankMode, gridOpen, nextSlide]);

  // Render active slide at crisp Retina resolution fitted perfectly to viewport
  const currentDesc = activePages[slideIdx];
  useEffect(() => {
    let cancelled = false;
    let renderTask: { cancel: () => void; promise: Promise<void> } | null = null;

    const renderSlide = async () => {
      const canvas = canvasRef.current;
      if (!canvas || !currentDesc) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      const maxW = Math.max(320, viewportSize.w - 48);
      const maxH = Math.max(240, viewportSize.h - 48);
      const dpr = Math.min(window.devicePixelRatio || 1, 2);

      let targetDoc: PDFDocumentProxy | null = pdfDoc;
      let targetPageIndex: number | null = currentDesc.sourcePageIndex;
      if (currentDesc.externalPdfBase64 && currentDesc.externalSourcePageIndex) {
        try {
          targetDoc = await getOrLoadExternalPdfProxy(tab.id, currentDesc.externalPdfBase64);
          targetPageIndex = currentDesc.externalSourcePageIndex;
        } catch {
          targetDoc = null;
          targetPageIndex = null;
        }
      }

      const combinedDelta =
        (((currentDesc.rotationDelta + (tab.viewRotation ?? 0)) % 360) + 360) % 360;

      if (!targetDoc || targetPageIndex === null) {
        const isSwapped = combinedDelta === 90 || combinedDelta === 270;
        const bw = isSwapped ? currentDesc.heightPt : currentDesc.widthPt;
        const bh = isSwapped ? currentDesc.widthPt : currentDesc.heightPt;
        const ratio = Math.min(maxW / Math.max(1, bw), maxH / Math.max(1, bh));
        const cssW = Math.round(bw * ratio);
        const cssH = Math.round(bh * ratio);
        setSlidePx({ w: cssW, h: cssH });
        canvas.width = Math.round(cssW * dpr);
        canvas.height = Math.round(cssH * dpr);
        canvas.style.width = `${cssW}px`;
        canvas.style.height = `${cssH}px`;
        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, cssW, cssH);
        return;
      }

      try {
        const page = await targetDoc.getPage(targetPageIndex);
        if (cancelled) return;
        const rot = (((page.rotate + combinedDelta) % 360) + 360) % 360;
        const baseVp = page.getViewport({ scale: 1, rotation: rot });
        const fitScale = Math.min(maxW / baseVp.width, maxH / baseVp.height);
        const vp = page.getViewport({ scale: fitScale, rotation: rot });

        const cssW = Math.round(vp.width);
        const cssH = Math.round(vp.height);
        setSlidePx({ w: cssW, h: cssH });

        canvas.width = Math.max(1, Math.round(vp.width * dpr));
        canvas.height = Math.max(1, Math.round(vp.height * dpr));
        canvas.style.width = `${cssW}px`;
        canvas.style.height = `${cssH}px`;

        ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, cssW, cssH);

        renderTask = page.render({ canvasContext: ctx, viewport: vp });
        await renderTask.promise;
      } catch {
        // ignore cancel
      }
    };

    renderSlide();
    return () => {
      cancelled = true;
      try {
        renderTask?.cancel();
      } catch {
        // ignore
      }
    };
  }, [currentDesc, pdfDoc, tab.id, tab.viewRotation, viewportSize.h, viewportSize.w]);

  // Presenter Keyboard Shortcuts
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        if (gridOpen) setGridOpen(false);
        else if (blankMode !== 'none') setBlankMode('none');
        else onExit();
        return;
      }
      if (e.key === 'ArrowRight' || e.key === 'ArrowDown' || e.key === ' ' || e.key === 'PageDown') {
        e.preventDefault();
        nextSlide();
      } else if (e.key === 'ArrowLeft' || e.key === 'ArrowUp' || e.key === 'PageUp') {
        e.preventDefault();
        prevSlide();
      } else if (e.key === 'Home') {
        e.preventDefault();
        goToSlide(0);
      } else if (e.key === 'End') {
        e.preventDefault();
        goToSlide(totalSlides - 1);
      } else if (e.key.toLowerCase() === 'b') {
        setBlankMode((m) => (m === 'black' ? 'none' : 'black'));
      } else if (e.key.toLowerCase() === 'w') {
        setBlankMode((m) => (m === 'white' ? 'none' : 'white'));
      } else if (e.key.toLowerCase() === 'g') {
        setGridOpen((v) => !v);
      } else if (e.key.toLowerCase() === 'l') {
        setPointerTool((p) => (p === 'laser' ? 'none' : 'laser'));
      } else if (e.key.toLowerCase() === 'p') {
        setPointerTool((p) => (p === 'pen' ? 'none' : 'pen'));
      } else if (e.key.toLowerCase() === 'e') {
        setStrokesBySlide((prev) => ({ ...prev, [slideIdx]: [] }));
      } else if (e.key.toLowerCase() === 'a') {
        setAutoPlay((v) => !v);
      }
    };
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [blankMode, goToSlide, gridOpen, nextSlide, onExit, prevSlide, slideIdx, totalSlides]);

  // Auto-hide HUD after 3s idle
  const bumpHudVisibility = useCallback(() => {
    setHudVisible(true);
    if (hideHudTimerRef.current) window.clearTimeout(hideHudTimerRef.current);
    hideHudTimerRef.current = window.setTimeout(() => {
      if (!gridOpen) setHudVisible(false);
    }, 3200);
  }, [gridOpen]);

  useEffect(() => {
    bumpHudVisibility();
    return () => {
      if (hideHudTimerRef.current) window.clearTimeout(hideHudTimerRef.current);
    };
  }, [bumpHudVisibility]);

  // Pointer & Live Pen Handlers on Slide
  const handleStageMouseMove = (e: React.MouseEvent) => {
    bumpHudVisibility();
    if (pointerTool === 'laser') {
      const pt = { x: e.clientX, y: e.clientY };
      setLaserPos(pt);
      setLaserTrail((prev) => [...prev.slice(-8), pt]);
    } else {
      setLaserPos(null);
    }
  };

  const toSlideNorm = (clientX: number, clientY: number) => {
    const r = slideFrameRef.current?.getBoundingClientRect();
    if (!r) return { x: 0, y: 0 };
    return {
      x: Math.max(0, Math.min(1, (clientX - r.left) / Math.max(1, r.width))),
      y: Math.max(0, Math.min(1, (clientY - r.top) / Math.max(1, r.height))),
    };
  };

  const handleSlidePointerDown = (e: React.PointerEvent) => {
    if (e.button === 2) {
      e.preventDefault();
      prevSlide();
      return;
    }
    if (pointerTool === 'pen' && e.button === 0) {
      e.currentTarget.setPointerCapture(e.pointerId);
      const pt = toSlideNorm(e.clientX, e.clientY);
      setActiveStroke({ id: crypto.randomUUID(), color: penColor, points: [pt] });
    } else if (pointerTool !== 'pen' && e.button === 0) {
      nextSlide();
    }
  };

  const handleSlidePointerMove = (e: React.PointerEvent) => {
    if (!activeStroke) return;
    const pt = toSlideNorm(e.clientX, e.clientY);
    setActiveStroke((prev) => (prev ? { ...prev, points: [...prev.points, pt] } : null));
  };

  const handleSlidePointerUp = () => {
    if (activeStroke && activeStroke.points.length > 1) {
      setStrokesBySlide((prev) => ({
        ...prev,
        [slideIdx]: [...(prev[slideIdx] || []), activeStroke],
      }));
    }
    setActiveStroke(null);
  };

  // Slide Transition CSS style
  const transitionStyle: React.CSSProperties = useMemo(() => {
    if (transition === 'none') return {};
    if (animPhase === 'enter') {
      if (transition === 'fade') return { opacity: 0.15, transition: 'none' };
      if (transition === 'slide')
        return {
          opacity: 0.25,
          transform: `translateX(${direction * 64}px)`,
          transition: 'none',
        };
      if (transition === 'zoom')
        return { opacity: 0.2, transform: 'scale(0.94)', transition: 'none' };
    }
    return {
      opacity: 1,
      transform: 'translateX(0px) scale(1)',
      transition:
        'opacity 320ms cubic-bezier(0.22,1,0.36,1), transform 360ms cubic-bezier(0.22,1,0.36,1)',
    };
  }, [animPhase, direction, transition]);

  const currentStrokes = strokesBySlide[slideIdx] || [];
  const currentPageNum = slideIdx + 1;
  const pageTextEdits = tab.edits.textEdits.filter((t) => t.pageNumber === currentPageNum);
  // P1-14: Exclude native imported annotations since PDF.js already renders them on the canvas
  const pageAnnotations = tab.edits.annotations.filter(
    (a) => a.pageNumber === currentPageNum && !a.isNativeImported
  );
  const pageSignatures = tab.edits.signatures.filter((s) => s.pageNumber === currentPageNum);
  const pageImages = tab.edits.images.filter((i) => i.pageNumber === currentPageNum);
  const pageRedactions = tab.edits.redactions.filter((r) => r.pageNumber === currentPageNum);
  const pageCrop = tab.edits.crops[currentPageNum];
  const watermark = tab.edits.watermark;
  const headerFooter = tab.edits.headerFooter;
  const showWatermark =
    watermark.enabled &&
    ((watermark.mode === 'text' && Boolean(watermark.text.trim())) ||
      (watermark.mode === 'image' && Boolean(watermark.imageDataUrl))) &&
    parsePageRange(watermark.pageRange, totalSlides).has(currentPageNum);

  const formatSlideSlot = (tpl: string) => {
    const bates = `${headerFooter.batesPrefix}${String(
      headerFooter.batesStart + currentPageNum - 1
    ).padStart(headerFooter.batesDigits, '0')}`;
    return tpl
      .replace(/\{page\}/g, String(currentPageNum))
      .replace(/\{total\}/g, String(totalSlides))
      .replace(/\{date\}/g, new Date().toLocaleDateString('vi-VN'))
      .replace(/\{bates\}/g, bates);
  };

  const slideScale = slidePx.w / Math.max(1, currentDesc?.widthPt || 595);

  const slideFontKey = pageTextEdits.map((t) => t.fontFamily).join('|');
  useEffect(() => {
    new Set(pageTextEdits.map((t) => t.fontFamily)).forEach((ff) => {
      void ensureFontLoadedForDisplay(ff);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [slideFontKey]);

  return (
    <div
      onMouseMove={handleStageMouseMove}
      onContextMenu={(e) => {
        e.preventDefault();
      }}
      className={`fixed inset-0 z-50 bg-[#141210] flex items-center justify-center overflow-hidden select-none ${
        pointerTool === 'laser' ? 'cursor-none' : pointerTool === 'pen' ? 'cursor-crosshair' : ''
      }`}
    >
      {/* Centered Single Slide Frame */}
      <div
        ref={slideFrameRef}
        onPointerDown={handleSlidePointerDown}
        onPointerMove={handleSlidePointerMove}
        onPointerUp={handleSlidePointerUp}
        style={{
          width: `${slidePx.w}px`,
          height: `${slidePx.h}px`,
          ...transitionStyle,
        }}
        className={`relative rounded-lg overflow-hidden shadow-[0_36px_110px_rgba(0,0,0,0.95),0_0_0_1px_rgba(226,232,240,0.12)] pdf-paper-${paperTheme}`}
      >
        <canvas ref={canvasRef} className="pdf-render-canvas block w-full h-full pointer-events-none" />

        {/* Render existing document overlays (Annotations, Text Edits, Images, Signatures) cleanly on Slide */}
        <svg
          width={slidePx.w}
          height={slidePx.h}
          viewBox={`0 0 ${slidePx.w} ${slidePx.h}`}
          className="absolute inset-0 w-full h-full pointer-events-none"
        >
          {pageAnnotations.map((ann) => {
            if (ann.kind === 'highlight' && ann.rects) {
              return ann.rects.map((r, i) => (
                <rect
                  key={`${ann.id}_${i}`}
                  x={r.x * slidePx.w}
                  y={r.y * slidePx.h}
                  width={r.width * slidePx.w}
                  height={r.height * slidePx.h}
                  fill={ann.color}
                  fillOpacity={ann.opacity}
                />
              ));
            }
            if ((ann.kind === 'underline' || ann.kind === 'strikethrough' || ann.kind === 'squiggly') && ann.rects) {
              return ann.rects.map((r, i) => {
                const y =
                  ann.kind === 'strikethrough'
                    ? (r.y + r.height * 0.5) * slidePx.h
                    : (r.y + r.height) * slidePx.h;
                return (
                  <line
                    key={`${ann.id}_${i}`}
                    x1={r.x * slidePx.w}
                    y1={y}
                    x2={(r.x + r.width) * slidePx.w}
                    y2={y}
                    stroke={ann.color}
                    strokeWidth={Math.max(2, ann.strokeWidth)}
                  />
                );
              });
            }
            if (ann.kind === 'ink' && ann.points) {
              return (
                <path
                  key={ann.id}
                  d={pointsToSmoothSvgPath(ann.points, slidePx.w, slidePx.h)}
                  fill="none"
                  stroke={ann.color}
                  strokeWidth={ann.strokeWidth * slideScale}
                  strokeLinecap="round"
                  strokeOpacity={ann.opacity}
                />
              );
            }
            if (ann.kind === 'rect' && ann.rect) {
              return (
                <rect
                  key={ann.id}
                  x={ann.rect.x * slidePx.w}
                  y={ann.rect.y * slidePx.h}
                  width={ann.rect.width * slidePx.w}
                  height={ann.rect.height * slidePx.h}
                  stroke={ann.color}
                  strokeWidth={ann.strokeWidth}
                  strokeDasharray={ann.dashed ? '6 4' : undefined}
                  fill={ann.fillColor || 'transparent'}
                  fillOpacity={0.22}
                  strokeOpacity={ann.opacity}
                />
              );
            }
            if (ann.kind === 'ellipse' && ann.rect) {
              return (
                <ellipse
                  key={ann.id}
                  cx={(ann.rect.x + ann.rect.width / 2) * slidePx.w}
                  cy={(ann.rect.y + ann.rect.height / 2) * slidePx.h}
                  rx={(ann.rect.width / 2) * slidePx.w}
                  ry={(ann.rect.height / 2) * slidePx.h}
                  stroke={ann.color}
                  strokeWidth={ann.strokeWidth}
                  strokeDasharray={ann.dashed ? '6 4' : undefined}
                  fill={ann.fillColor || 'transparent'}
                  fillOpacity={0.22}
                  strokeOpacity={ann.opacity}
                />
              );
            }
            if ((ann.kind === 'line' || ann.kind === 'arrow') && ann.points && ann.points.length >= 2) {
              const p1 = ann.points[0];
              const p2 = ann.points[ann.points.length - 1];
              const x1 = p1.x * slidePx.w;
              const y1 = p1.y * slidePx.h;
              const x2 = p2.x * slidePx.w;
              const y2 = p2.y * slidePx.h;
              const ang = Math.atan2(y2 - y1, x2 - x1);
              const hl = 12;
              return (
                <g key={ann.id}>
                  <line
                    x1={x1}
                    y1={y1}
                    x2={x2}
                    y2={y2}
                    stroke={ann.color}
                    strokeWidth={ann.strokeWidth}
                    strokeDasharray={ann.dashed ? '6 4' : undefined}
                    strokeOpacity={ann.opacity}
                  />
                  {ann.kind === 'arrow' && (
                    <polyline
                      points={`${x2 - hl * Math.cos(ang - Math.PI / 6)},${y2 - hl * Math.sin(ang - Math.PI / 6)} ${x2},${y2} ${x2 - hl * Math.cos(ang + Math.PI / 6)},${y2 - hl * Math.sin(ang + Math.PI / 6)}`}
                      fill="none"
                      stroke={ann.color}
                      strokeWidth={ann.strokeWidth}
                    />
                  )}
                </g>
              );
            }
            if ((ann.kind === 'polygon' || ann.kind === 'measurement') && ann.points && ann.points.length >= 2) {
              const ptsStr = ann.points
                .map((p) => `${(p.x * slidePx.w).toFixed(1)},${(p.y * slidePx.h).toFixed(1)}`)
                .join(' ');
              const isClosed = ann.kind === 'polygon' || ann.measureKind === 'area';
              const mid = ann.points[Math.floor(ann.points.length / 2)];
              return (
                <g key={ann.id}>
                  {isClosed ? (
                    <polygon points={ptsStr} fill={ann.color} fillOpacity={0.14} stroke={ann.color} strokeWidth={ann.strokeWidth} />
                  ) : (
                    <polyline points={ptsStr} fill="none" stroke={ann.color} strokeWidth={ann.strokeWidth} />
                  )}
                  {ann.kind === 'measurement' && ann.text && (
                    <text x={mid.x * slidePx.w} y={mid.y * slidePx.h - 10} textAnchor="middle" fill={ann.color} fontSize={12} fontWeight={700}>
                      {ann.text}
                    </text>
                  )}
                </g>
              );
            }
            return null;
          })}

          {/* Temporary Live Presenter Pen Strokes */}
          {currentStrokes.map((st) => (
            <path
              key={st.id}
              d={pointsToSmoothSvgPath(st.points, slidePx.w, slidePx.h)}
              fill="none"
              stroke={st.color}
              strokeWidth={4}
              strokeLinecap="round"
              strokeLinejoin="round"
              filter={`drop-shadow(0 0 6px ${st.color})`}
            />
          ))}
          {activeStroke && activeStroke.points.length > 1 && (
            <path
              d={pointsToSmoothSvgPath(activeStroke.points, slidePx.w, slidePx.h)}
              fill="none"
              stroke={activeStroke.color}
              strokeWidth={4}
              strokeLinecap="round"
              strokeLinejoin="round"
              filter={`drop-shadow(0 0 6px ${activeStroke.color})`}
            />
          )}
        </svg>

        {/* Render Text Edits on Slide */}
        {pageTextEdits.map((te) => {
          const scaleFactor = slidePx.w / Math.max(1, currentDesc?.widthPt || 595);
          return (
            <div
              key={te.id}
              style={{
                position: 'absolute',
                left: `${te.rect.x * 100}%`,
                top: `${te.rect.y * 100}%`,
                width: `${te.rect.width * 100}%`,
                minHeight: `${te.rect.height * 100}%`,
                fontFamily: resolveCssFontFamily(te.fontFamily),
                fontSize: `${te.fontSize * scaleFactor}px`,
                fontWeight: te.bold ? 700 : 400,
                fontStyle: te.italic ? 'italic' : 'normal',
                textDecoration: [
                  te.underline ? 'underline' : '',
                  te.strikethrough ? 'line-through' : '',
                ]
                  .filter(Boolean)
                  .join(' '),
                color: te.color,
                backgroundColor:
                  te.backgroundColor && te.backgroundColor !== 'transparent'
                    ? te.backgroundColor
                    : 'transparent',
                textAlign: te.align,
                lineHeight: te.lineHeight,
                letterSpacing: te.letterSpacing ? `${te.letterSpacing * scaleFactor}px` : undefined,
                opacity: te.opacity ?? 1,
                transform: te.rotation ? `rotate(${te.rotation}deg)` : undefined,
                whiteSpace: 'pre-wrap',
                pointerEvents: 'none',
              }}
              className="minpdf-text-edit-box"
            >
              {applyTextTransform(te.text, te.textTransform)}
            </div>
          );
        })}

        {/* Stamps, Watermark, Header/Footer, Crop & Redactions on Slide */}
        {pageAnnotations
          .filter((a) => a.kind === 'stamp' && a.rect)
          .map((ann) => (
            <div
              key={ann.id}
              style={{
                position: 'absolute',
                left: `${ann.rect!.x * 100}%`,
                top: `${ann.rect!.y * 100}%`,
                width: `${ann.rect!.width * 100}%`,
                height: `${ann.rect!.height * 100}%`,
                borderColor: ann.color,
                color: ann.color,
                opacity: ann.opacity,
              }}
              className="border-2 rounded-lg flex items-center justify-center font-extrabold tracking-widest uppercase pointer-events-none"
            >
              {ann.stampImageDataUrl ? (
                <img src={ann.stampImageDataUrl} alt="" className="w-full h-full object-contain" />
              ) : (
                <span style={{ fontSize: `${Math.max(10, 14 * slideScale)}px` }}>{ann.text}</span>
              )}
            </div>
          ))}

        {showWatermark && (
          <div
            className="absolute inset-0 pointer-events-none flex items-center justify-center overflow-hidden"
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
                      className="object-contain"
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
                  className="object-contain"
                />
              )
            ) : watermark.tiled ? (
              <div className="grid grid-cols-3 gap-12 w-full h-full place-items-center">
                {Array.from({ length: 9 }).map((_, idx) => (
                  <span
                    key={idx}
                    className="font-bold whitespace-nowrap"
                    style={{
                      color: watermark.color,
                      fontSize: `${Math.max(12, watermark.fontSize * slideScale * 0.55)}px`,
                      transform: `rotate(${watermark.rotation}deg)`,
                    }}
                  >
                    {watermark.text}
                  </span>
                ))}
              </div>
            ) : (
              <span
                className="font-bold whitespace-nowrap"
                style={{
                  color: watermark.color,
                  fontSize: `${Math.max(16, watermark.fontSize * slideScale)}px`,
                  transform: `rotate(${watermark.rotation}deg)`,
                }}
              >
                {watermark.text}
              </span>
            )}
          </div>
        )}

        {headerFooter.enabled && (
          <div
            className="absolute inset-0 pointer-events-none flex flex-col justify-between px-6 py-3"
            style={{
              color: headerFooter.color,
              fontSize: `${Math.max(8, headerFooter.fontSize * slideScale)}px`,
            }}
          >
            <div className="grid grid-cols-3 w-full">
              <span className="text-left">{formatSlideSlot(headerFooter.headerLeft)}</span>
              <span className="text-center">{formatSlideSlot(headerFooter.headerCenter)}</span>
              <span className="text-right">{formatSlideSlot(headerFooter.headerRight)}</span>
            </div>
            <div className="grid grid-cols-3 w-full">
              <span className="text-left">{formatSlideSlot(headerFooter.footerLeft)}</span>
              <span className="text-center">{formatSlideSlot(headerFooter.footerCenter)}</span>
              <span className="text-right">{formatSlideSlot(headerFooter.footerRight)}</span>
            </div>
          </div>
        )}

        {pageRedactions.map((mark) => (
          <div
            key={mark.id}
            style={{
              position: 'absolute',
              left: `${mark.rect.x * 100}%`,
              top: `${mark.rect.y * 100}%`,
              width: `${mark.rect.width * 100}%`,
              height: `${mark.rect.height * 100}%`,
              backgroundColor: mark.fillColor || '#141210',
            }}
            className="flex items-center justify-center pointer-events-none"
          >
            <span className="text-[10px] font-mono font-bold text-[#E2E8F0]">{mark.overlayText}</span>
          </div>
        ))}

        {pageCrop && (
          <div
            className="absolute inset-0 pointer-events-none"
            style={{
              borderTop: `${pageCrop.top * slidePx.h}px solid rgba(20, 18, 16, 0.88)`,
              borderBottom: `${pageCrop.bottom * slidePx.h}px solid rgba(20, 18, 16, 0.88)`,
              borderLeft: `${pageCrop.left * slidePx.w}px solid rgba(20, 18, 16, 0.88)`,
              borderRight: `${pageCrop.right * slidePx.w}px solid rgba(20, 18, 16, 0.88)`,
            }}
          />
        )}

        {/* Render Inserted Images & Signatures on Slide */}
        {pageImages.map((img) => {
          const clipInset = img.crop
            ? `inset(${img.crop.top * 100}% ${img.crop.right * 100}% ${img.crop.bottom * 100}% ${img.crop.left * 100}%)`
            : undefined;
          return (
            <img
              key={img.id}
              src={img.dataUrl}
              alt=""
              style={{
                position: 'absolute',
                left: `${img.rect.x * 100}%`,
                top: `${img.rect.y * 100}%`,
                width: `${img.rect.width * 100}%`,
                height: `${img.rect.height * 100}%`,
                opacity: img.opacity,
                transform: `rotate(${img.rotation}deg)`,
                clipPath: clipInset,
                objectFit: 'contain',
                pointerEvents: 'none',
              }}
            />
          );
        })}
        {pageSignatures.map((sig) => (
          <div
            key={sig.id}
            style={{
              position: 'absolute',
              left: `${sig.rect.x * 100}%`,
              top: `${sig.rect.y * 100}%`,
              width: `${sig.rect.width * 100}%`,
              height: `${sig.rect.height * 100}%`,
              pointerEvents: 'none',
            }}
            className="flex flex-col"
          >
            <img src={sig.dataUrl} alt="" className="w-full flex-1 min-h-0 object-contain" />
            {sig.showMetadataBadge && (
              <div
                style={{ fontSize: `${Math.max(7, 7.5 * slideScale)}px` }}
                className="text-stone-700 font-mono text-center truncate bg-white/75 px-1 rounded-sm"
              >
                {sig.signerName} • {sig.timestamp}
              </div>
            )}
          </div>
        ))}
      </div>

      {/* Blackout / Whiteout Screen Overlay (B / W) */}
      {blankMode !== 'none' && (
        <div
          onClick={() => setBlankMode('none')}
          className={`fixed inset-0 z-55 flex flex-col items-center justify-center cursor-pointer ${
            blankMode === 'black' ? 'bg-black text-[#64748B]' : 'bg-white text-slate-400'
          }`}
        >
          <span className="text-xs font-mono opacity-40">
            {lang === 'vi'
              ? 'Nhấn B / W hoặc nhấp chuột để tiếp tục trình chiếu'
              : 'Press B / W or click to resume presentation'}
          </span>
        </div>
      )}

      {/* Glowing Laser Pointer with Comet Trail */}
      {pointerTool === 'laser' && laserPos && !gridOpen && blankMode === 'none' && (
        <div className="fixed inset-0 pointer-events-none z-60">
          {laserTrail.map((pt, i) => {
            const alpha = ((i + 1) / laserTrail.length) * 0.45;
            const size = 6 + (i / laserTrail.length) * 8;
            return (
              <div
                key={i}
                style={{
                  left: pt.x - size / 2,
                  top: pt.y - size / 2,
                  width: size,
                  height: size,
                  backgroundColor: laserColor,
                  opacity: alpha,
                }}
                className="fixed rounded-full blur-[2px]"
              />
            );
          })}
          <div
            style={{
              left: laserPos.x - 8,
              top: laserPos.y - 8,
              backgroundColor: laserColor,
              boxShadow: `0 0 18px 6px ${laserColor}, 0 0 38px 10px ${laserColor}88`,
            }}
            className="fixed w-4 h-4 rounded-full border-2 border-white"
          />
        </div>
      )}

      {/* Auto-Play Progress Beam at Bottom Edge */}
      {autoPlay && (
        <div className="fixed bottom-0 inset-x-0 h-1 bg-white/10 z-55">
          <div
            className="h-full bg-gradient-to-r from-[var(--accent-primary)] to-[var(--accent-secondary)] transition-all duration-75"
            style={{ width: `${Math.round(autoProgress * 100)}%` }}
          />
        </div>
      )}

      {/* Slide Overview Grid Modal (G) */}
      {gridOpen && (
        <div
          onClick={() => setGridOpen(false)}
          className="fixed inset-0 z-60 bg-[#141210]/90 backdrop-blur-xl p-8 flex flex-col animate-glass-in"
        >
          <div
            className="flex items-center justify-between mb-6 max-w-6xl w-full mx-auto"
            onClick={(e) => e.stopPropagation()}
          >
            <div>
              <h2 className="text-lg font-bold text-cyber-gradient">
                {lang === 'vi' ? 'Tổng Quan Tất Cả Slide' : 'Slide Overview Grid'} ({totalSlides})
              </h2>
              <p className="text-xs text-[#94A3B8]">
                {lang === 'vi'
                  ? 'Nhấp vào slide bất kỳ để nhảy tới ngay lập tức (Phím G hoặc ESC để đóng)'
                  : 'Click any slide to jump immediately (Press G or ESC to close)'}
              </p>
            </div>
            <button
              onClick={() => setGridOpen(false)}
              className="glass-pill-btn w-9 h-9 rounded-xl"
            >
              <X className="w-4 h-4" />
            </button>
          </div>
          <div
            onClick={(e) => e.stopPropagation()}
            className="flex-1 overflow-y-auto max-w-6xl w-full mx-auto grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 gap-4 content-start"
          >
            {activePages.map((desc, idx) => (
              <button
                key={desc.uid}
                onClick={() => {
                  goToSlide(idx);
                  setGridOpen(false);
                }}
                className={`rounded-2xl p-2.5 text-left border ${
                  idx === slideIdx
                    ? 'bg-[var(--accent-primary-bg)] border-[var(--accent-primary)] scale-[1.02]'
                    : 'bg-[var(--surface-card)] border-[var(--border-hairline)] hover:border-[var(--border-accent)]'
                }`}
              >
                <LazyPdfThumbnail
                  tabId={tab.id}
                  pdfDoc={pdfDoc}
                  pageDesc={desc}
                  targetWidth={210}
                  blankLabel={lang === 'vi' ? 'Trang trắng' : 'Blank'}
                />
                <div className="mt-2 flex items-center justify-between text-xs font-mono">
                  <span
                    className={
                      idx === slideIdx
                        ? 'text-[var(--accent-primary)] font-bold'
                        : 'text-[var(--chrome-secondary)]'
                    }
                  >
                    Slide {idx + 1}
                  </span>
                </div>
              </button>
            ))}
          </div>
        </div>
      )}

      {/* Auto-Hiding Floating Liquid Glass Presenter Control Bar */}
      <div
        onMouseEnter={bumpHudVisibility}
        className={`fixed bottom-5 left-1/2 -translate-x-1/2 z-58 transition-all duration-300 ${
          hudVisible || gridOpen
            ? 'opacity-100 translate-y-0'
            : 'opacity-0 translate-y-4 pointer-events-none'
        }`}
      >
        <div className="glass-modal rounded-full px-3.5 py-2 flex items-center gap-1.5 whitespace-nowrap">
          {/* Prev / Counter / Next */}
          <button
            onClick={prevSlide}
            className="glass-pill-btn w-8 h-8 rounded-full"
            title={lang === 'vi' ? 'Slide trước (←)' : 'Previous slide (←)'}
          >
            <ChevronLeft className="w-4 h-4" />
          </button>
          <span className="text-xs font-mono font-bold px-2 text-[var(--chrome-platinum)]">
            <span className="text-[var(--accent-primary)]">{slideIdx + 1}</span> / {totalSlides}
          </span>
          <button
            onClick={nextSlide}
            className="glass-pill-btn w-8 h-8 rounded-full"
            title={lang === 'vi' ? 'Slide tiếp theo (→ / Space)' : 'Next slide (→ / Space)'}
          >
            <ChevronRight className="w-4 h-4" />
          </button>

          <div className="w-px h-5 bg-white/10 mx-1" />

          {/* Laser Pointer (L) */}
          <button
            data-active={pointerTool === 'laser'}
            onClick={() => {
              if (pointerTool === 'laser') {
                setLaserColor((c) => (c === '#D4933E' ? '#F43F5E' : '#D4933E'));
              } else {
                setPointerTool('laser');
              }
            }}
            className="glass-pill-btn h-8 px-2.5 rounded-full text-xs"
            title={
              lang === 'vi'
                ? 'Con trỏ Laser (L) — nhấp lần nữa để đổi màu Vàng Ochre/Đỏ'
                : 'Laser Pointer (L) — click again to toggle Ochre/Red'
            }
          >
            <Pointer className="w-3.5 h-3.5" style={{ color: laserColor }} />
            <span className="hidden md:inline">Laser</span>
          </button>

          {/* Live Presenter Pen (P) + Eraser (E) */}
          <button
            data-active={pointerTool === 'pen'}
            onClick={() => setPointerTool((p) => (p === 'pen' ? 'none' : 'pen'))}
            className="glass-pill-btn h-8 px-2.5 rounded-full text-xs"
            title={lang === 'vi' ? 'Bút vẽ thuyết trình trực tiếp (P)' : 'Live presenter pen (P)'}
          >
            <PenTool className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
            <span className="hidden md:inline">{lang === 'vi' ? 'Bút vẽ' : 'Pen'}</span>
          </button>

          {pointerTool === 'pen' && (
            <div className="flex items-center gap-1 px-1">
              {['#D4933E', '#F59E0B', '#F43F5E', '#10B981'].map((c) => (
                <button
                  key={c}
                  onClick={() => setPenColor(c)}
                  className={`w-4 h-4 rounded-full border ${
                    penColor === c ? 'ring-2 ring-white border-white' : 'border-white/30'
                  }`}
                  style={{ backgroundColor: c }}
                />
              ))}
            </div>
          )}

          {currentStrokes.length > 0 && (
            <button
              onClick={() => setStrokesBySlide((prev) => ({ ...prev, [slideIdx]: [] }))}
              className="glass-pill-btn w-8 h-8 rounded-full text-rose-300"
              title={lang === 'vi' ? 'Xóa nét vẽ trên slide này (E)' : 'Clear drawings on this slide (E)'}
            >
              <Eraser className="w-3.5 h-3.5" />
            </button>
          )}

          <div className="w-px h-5 bg-white/10 mx-1" />

          {/* Transition Selector */}
          <button
            onClick={() => {
              const order: TransitionKind[] = ['fade', 'slide', 'zoom', 'none'];
              setTransition(order[(order.indexOf(transition) + 1) % order.length]);
            }}
            className="glass-pill-btn h-8 px-2.5 rounded-full text-xs"
            title={lang === 'vi' ? 'Đổi hiệu ứng chuyển slide' : 'Switch slide transition'}
          >
            <Sparkles className="w-3.5 h-3.5 text-[var(--accent-secondary)]" />
            <span className="capitalize hidden lg:inline">{transition}</span>
          </button>

          {/* Auto-play Slideshow (A) */}
          <button
            data-active={autoPlay}
            onClick={() => setAutoPlay((v) => !v)}
            className="glass-pill-btn h-8 px-2.5 rounded-full text-xs"
            title={lang === 'vi' ? 'Tự động chuyển slide (A)' : 'Auto-advance slides (A)'}
          >
            {autoPlay ? <Pause className="w-3.5 h-3.5 text-[var(--accent-primary)]" /> : <Play className="w-3.5 h-3.5" />}
            <span className="font-mono text-[11px]">{autoPlaySeconds}s</span>
          </button>

          <button
            onClick={() =>
              setAutoPlaySeconds((s) => (s === 3 ? 5 : s === 5 ? 10 : s === 10 ? 15 : 3))
            }
            className="glass-pill-btn w-7 h-7 rounded-full text-[10px] font-mono"
            title={
              lang === 'vi'
                ? 'Đổi thời gian tự chuyển (3s / 5s / 10s / 15s)'
                : 'Change auto-play interval (3s / 5s / 10s / 15s)'
            }
          >
            ⏱
          </button>

          <button
            data-active={loopSlides}
            onClick={() => setLoopSlides((v) => !v)}
            className="glass-pill-btn w-8 h-8 rounded-full"
            title={lang === 'vi' ? 'Lặp vòng slide' : 'Loop slideshow'}
          >
            <Repeat className="w-3.5 h-3.5" />
          </button>

          <div className="w-px h-5 bg-white/10 mx-1" />

          {/* Blackout (B), Whiteout (W), Overview Grid (G) */}
          <button
            data-active={blankMode === 'black'}
            onClick={() => setBlankMode((m) => (m === 'black' ? 'none' : 'black'))}
            className="glass-pill-btn w-8 h-8 rounded-full"
            title={lang === 'vi' ? 'Màn hình đen tạm dừng (B)' : 'Blackout screen (B)'}
          >
            <MonitorOff className="w-3.5 h-3.5" />
          </button>
          <button
            data-active={blankMode === 'white'}
            onClick={() => setBlankMode((m) => (m === 'white' ? 'none' : 'white'))}
            className="glass-pill-btn w-8 h-8 rounded-full"
            title={lang === 'vi' ? 'Màn hình trắng (W)' : 'Whiteout screen (W)'}
          >
            <Square className="w-3 h-3 fill-current" />
          </button>
          <button
            data-active={gridOpen}
            onClick={() => setGridOpen((v) => !v)}
            className="glass-pill-btn w-8 h-8 rounded-full"
            title={lang === 'vi' ? 'Lưới tổng quan các slide (G)' : 'Slide overview grid (G)'}
          >
            <Grid className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
          </button>

          {/* Stopwatch (isolated so parent does not re-render every second) */}
          <PresentationClock />

          <div className="w-px h-5 bg-white/10 mx-1" />

          {/* Exit Presentation */}
          <button
            onClick={onExit}
            className="glass-pill-btn h-8 px-3 rounded-full text-xs text-rose-300 border-rose-500/40 hover:!bg-rose-500/20"
            title={lang === 'vi' ? 'Thoát trình chiếu (ESC)' : 'Exit presentation (ESC)'}
          >
            <X className="w-3.5 h-3.5" />
            <span>ESC</span>
          </button>
        </div>
      </div>
    </div>
  );
};
