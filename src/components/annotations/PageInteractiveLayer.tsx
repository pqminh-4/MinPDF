import React, { useEffect, useRef, useState } from 'react';
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  Check,
  Copy,
  CopyPlus,
  GripVertical,
  Highlighter,
  MessageSquare,
  RotateCcw,
  RotateCw,
  Send,
  Strikethrough,
  Trash2,
  Underline,
  X,
} from 'lucide-react';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import type { DetectedTextBlock } from '@/services/pdf/pdfRenderService';
import type {
  NormalizedPoint,
  NormalizedRect,
  OpenDocumentTab,
  PageCropConfig,
  PdfAnnotation,
} from '@/types/pdf';
import {
  formatMeasurementLabel,
  pointsToSmoothSvgPath,
  sampleBackgroundHexFromCanvas,
  sampleTextForegroundHexFromCanvas,
} from '@/utils/measurementUtils';
import {
  ensureFontLoadedForDisplay,
  resolveCssFontFamily,
} from '@/services/fonts/fontRegistryService';
import { FontPicker } from '@/components/common/FontPicker';

interface PageInteractiveLayerProps {
  tab: OpenDocumentTab;
  logicalPageNumber: number;
  pageWidthPx: number;
  pageHeightPx: number;
  pageWidthPt: number;
  pageHeightPt: number;
  detectedBlocks: DetectedTextBlock[];
  canvasRef: React.RefObject<HTMLCanvasElement | null>;
  surfaceRef: React.RefObject<HTMLDivElement | null>;
  readOnly?: boolean;
}

const TEXT_MARKUP_TOOLS = new Set(['highlight', 'underline', 'squiggly', 'strikethrough']);
const DRAG_SHAPE_TOOLS = new Set([
  'rect',
  'ellipse',
  'line',
  'arrow',
  'measureDistance',
  'redactArea',
  'formText',
  'formCheckbox',
  'formDropdown',
  'formSignature',
]);
const POLY_TOOLS = new Set(['polygon', 'measurePerimeter', 'measureArea']);

export const PageInteractiveLayer: React.FC<PageInteractiveLayerProps> = ({
  tab,
  logicalPageNumber,
  pageWidthPx,
  pageHeightPx,
  pageWidthPt,
  pageHeightPt,
  detectedBlocks,
  canvasRef,
  surfaceRef,
  readOnly = false,
}) => {
  const { lang } = useTranslation();
  const activeTool = useWorkspaceStore((s) => s.activeTool);
  const toolStyle = useWorkspaceStore((s) => s.toolStyle);
  const authorName = useWorkspaceStore((s) => s.authorName);
  const selectedAnnotationId = useWorkspaceStore((s) => s.selectedAnnotationId);
  const selectedTextEditId = useWorkspaceStore((s) => s.selectedTextEditId);
  const selectedImageId = useWorkspaceStore((s) => s.selectedImageId);
  const selectedSignatureId = useWorkspaceStore((s) => s.selectedSignatureId);
  const selectedFormFieldId = useWorkspaceStore((s) => s.selectedFormFieldId);
  const activeSignatureToPlace = useWorkspaceStore((s) => s.activeSignatureToPlace);

  const pushUndoCheckpoint = useWorkspaceStore((s) => s.pushUndoCheckpoint);
  const addAnnotation = useWorkspaceStore((s) => s.addAnnotation);
  const updateAnnotation = useWorkspaceStore((s) => s.updateAnnotation);
  const deleteAnnotation = useWorkspaceStore((s) => s.deleteAnnotation);
  const selectAnnotation = useWorkspaceStore((s) => s.selectAnnotation);

  const addTextEdit = useWorkspaceStore((s) => s.addTextEdit);
  const updateTextEdit = useWorkspaceStore((s) => s.updateTextEdit);
  const deleteTextEdit = useWorkspaceStore((s) => s.deleteTextEdit);
  const selectTextEdit = useWorkspaceStore((s) => s.selectTextEdit);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const pushToast = useWorkspaceStore((s) => s.pushToast);

  const updateImageItem = useWorkspaceStore((s) => s.updateImageItem);
  const deleteImageItem = useWorkspaceStore((s) => s.deleteImageItem);
  const selectImageItem = useWorkspaceStore((s) => s.selectImageItem);

  const addFormField = useWorkspaceStore((s) => s.addFormField);
  const updateFormField = useWorkspaceStore((s) => s.updateFormField);
  const deleteFormField = useWorkspaceStore((s) => s.deleteFormField);
  const selectFormField = useWorkspaceStore((s) => s.selectFormField);

  const addPlacedSignature = useWorkspaceStore((s) => s.addPlacedSignature);
  const updatePlacedSignature = useWorkspaceStore((s) => s.updatePlacedSignature);
  const deletePlacedSignature = useWorkspaceStore((s) => s.deletePlacedSignature);
  const selectSignature = useWorkspaceStore((s) => s.selectSignature);
  const setActiveSignatureToPlace = useWorkspaceStore((s) => s.setActiveSignatureToPlace);

  const addRedactionMark = useWorkspaceStore((s) => s.addRedactionMark);
  const deleteRedactionMark = useWorkspaceStore((s) => s.deleteRedactionMark);

  const setPageCrop = useWorkspaceStore((s) => s.setPageCrop);
  const applyCropToPages = useWorkspaceStore((s) => s.applyCropToPages);

  // Local transient drawing state
  const [inkPoints, setInkPoints] = useState<NormalizedPoint[] | null>(null);
  const [dragBox, setDragBox] = useState<{ start: NormalizedPoint; curr: NormalizedPoint } | null>(
    null
  );
  const [polyPoints, setPolyPoints] = useState<NormalizedPoint[]>([]);
  const [isErasingDrag, setIsErasingDrag] = useState(false);
  const [expandedNoteIds, setExpandedNoteIds] = useState<Set<string>>(() => new Set());
  const [replyDrafts, setReplyDrafts] = useState<Record<string, string>>({});
  const [newlyAddedTextId, setNewlyAddedTextId] = useState<string | null>(null);
  const justDismissedTextRef = useRef<number>(0);
  const [quickSelection, setQuickSelection] = useState<{
    rects: NormalizedRect[];
    text: string;
    anchorX: number;
    anchorY: number;
  } | null>(null);

  const savedCrop = tab.edits.crops[logicalPageNumber];
  const [draftCrop, setDraftCrop] = useState<PageCropConfig>(
    () =>
      savedCrop || {
        pageNumber: logicalPageNumber,
        top: 0.05,
        right: 0.05,
        bottom: 0.05,
        left: 0.05,
      }
  );

  // Keep draftCrop synchronized when tab, page, or saved crop resets/changes
  useEffect(() => {
    setDraftCrop(
      savedCrop || {
        pageNumber: logicalPageNumber,
        top: 0.05,
        right: 0.05,
        bottom: 0.05,
        left: 0.05,
      }
    );
  }, [tab.id, logicalPageNumber, savedCrop]);

  const draggingObjRef = useRef<{
    kind: 'text' | 'image' | 'signature' | 'form' | 'annotation';
    id: string;
    startClientX: number;
    startClientY: number;
    origRect: NormalizedRect;
    origPoints?: NormalizedPoint[];
    mode: 'move' | 'resize';
    preserveAspect?: boolean;
  } | null>(null);

  const cropDragRef = useRef<{
    edge: 'top' | 'bottom' | 'left' | 'right';
    startClientX: number;
    startClientY: number;
    orig: PageCropConfig;
  } | null>(null);

  const toNormalized = (clientX: number, clientY: number, pressure = 0.5): NormalizedPoint => {
    const el = surfaceRef.current;
    if (!el) return { x: 0, y: 0, pressure };
    const r = el.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(1, (clientX - r.left) / Math.max(1, r.width))),
      y: Math.max(0, Math.min(1, (clientY - r.top) / Math.max(1, r.height))),
      pressure,
    };
  };

  // Escape cancels in-progress polygon / measurement points
  useEffect(() => {
    if (readOnly || polyPoints.length === 0) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') setPolyPoints([]);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [polyPoints.length, readOnly]);

  // Capture text selection for Highlight / Underline / Squiggly / Strikethrough + Quick Selection Bar
  useEffect(() => {
    if (readOnly) return;
    const el = surfaceRef.current;
    if (!el) return;
    const isMarkupMode = TEXT_MARKUP_TOOLS.has(activeTool);
    if (!isMarkupMode && activeTool !== 'select') {
      setQuickSelection(null);
      return;
    }

    const handleMouseUp = () => {
      const sel = window.getSelection();
      if (!sel || sel.isCollapsed || sel.rangeCount === 0) {
        setQuickSelection(null);
        return;
      }
      const range = sel.getRangeAt(0);
      const ancestor = range.commonAncestorContainer;
      const inThisPage =
        el.contains(ancestor) ||
        (typeof range.intersectsNode === 'function' && range.intersectsNode(el));
      if (!inThisPage) return;

      const surfaceRect = el.getBoundingClientRect();
      const rawRects = Array.from(range.getClientRects()).filter(
        (r) =>
          r.width > 2 &&
          r.height > 2 &&
          r.right > surfaceRect.left &&
          r.left < surfaceRect.right &&
          r.bottom > surfaceRect.top &&
          r.top < surfaceRect.bottom
      );
      if (rawRects.length === 0) return;

      const normRects: NormalizedRect[] = rawRects.map((r) => ({
        x: Math.max(0, (r.left - surfaceRect.left) / surfaceRect.width),
        y: Math.max(0, (r.top - surfaceRect.top) / surfaceRect.height),
        width: Math.min(1, r.width / surfaceRect.width),
        height: Math.min(1, r.height / surfaceRect.height),
      }));
      const selectedText = sel.toString().trim();

      if (isMarkupMode) {
        addAnnotation({
          id: crypto.randomUUID(),
          pageNumber: logicalPageNumber,
          kind: activeTool as PdfAnnotation['kind'],
          color: toolStyle.strokeColor,
          opacity: activeTool === 'highlight' ? 0.38 : toolStyle.opacity,
          strokeWidth: toolStyle.strokeWidth,
          rects: normRects,
          text: selectedText,
          author: authorName,
          createdAt: new Date().toISOString(),
          replies: [],
        });
        sel.removeAllRanges();
        setQuickSelection(null);
      } else {
        const first = normRects[0];
        setQuickSelection({
          rects: normRects,
          text: selectedText,
          anchorX: Math.min(0.85, Math.max(0.15, first.x + first.width / 2)),
          anchorY: Math.max(0.05, first.y),
        });
      }
    };

    window.addEventListener('mouseup', handleMouseUp);
    return () => window.removeEventListener('mouseup', handleMouseUp);
  }, [
    activeTool,
    addAnnotation,
    authorName,
    logicalPageNumber,
    readOnly,
    surfaceRef,
    toolStyle.opacity,
    toolStyle.strokeColor,
    toolStyle.strokeWidth,
  ]);

  // Global pointer listeners for moving/resizing ALL placed objects (recordHistory=false after single checkpoint!)
  useEffect(() => {
    if (readOnly) return;
    const handleMove = (e: PointerEvent) => {
      const cropDrag = cropDragRef.current;
      if (cropDrag) {
        const dx = (e.clientX - cropDrag.startClientX) / Math.max(1, pageWidthPx);
        const dy = (e.clientY - cropDrag.startClientY) / Math.max(1, pageHeightPx);
        setDraftCrop((prev) => {
          const next = { ...prev };
          if (cropDrag.edge === 'top') {
            next.top = Math.max(0, Math.min(0.45, Math.min(0.85 - prev.bottom, cropDrag.orig.top + dy)));
          } else if (cropDrag.edge === 'bottom') {
            next.bottom = Math.max(0, Math.min(0.45, Math.min(0.85 - prev.top, cropDrag.orig.bottom - dy)));
          } else if (cropDrag.edge === 'left') {
            next.left = Math.max(0, Math.min(0.45, Math.min(0.85 - prev.right, cropDrag.orig.left + dx)));
          } else if (cropDrag.edge === 'right') {
            next.right = Math.max(0, Math.min(0.45, Math.min(0.85 - prev.left, cropDrag.orig.right - dx)));
          }
          return next;
        });
        return;
      }

      const drag = draggingObjRef.current;
      if (!drag) return;
      const dx = (e.clientX - drag.startClientX) / Math.max(1, pageWidthPx);
      const dy = (e.clientY - drag.startClientY) / Math.max(1, pageHeightPx);

      if (drag.kind === 'annotation' && drag.origPoints) {
        const shifted = drag.origPoints.map((p) => ({
          ...p,
          x: Math.max(0, Math.min(1, p.x + dx)),
          y: Math.max(0, Math.min(1, p.y + dy)),
        }));
        updateAnnotation(drag.id, { points: shifted }, false);
        return;
      }

      let nextRect: NormalizedRect;
      if (drag.mode === 'move') {
        nextRect = {
          ...drag.origRect,
          x: Math.max(0, Math.min(1 - drag.origRect.width, drag.origRect.x + dx)),
          y: Math.max(0, Math.min(1 - drag.origRect.height, drag.origRect.y + dy)),
        };
      } else {
        const newW = Math.max(0.04, Math.min(1 - drag.origRect.x, drag.origRect.width + dx));
        let newH = Math.max(0.025, Math.min(1 - drag.origRect.y, drag.origRect.height + dy));
        if (e.shiftKey || drag.preserveAspect) {
          const aspect = drag.origRect.width / Math.max(0.001, drag.origRect.height);
          newH = Math.max(0.025, Math.min(1 - drag.origRect.y, newW / aspect));
        }
        nextRect = { ...drag.origRect, width: newW, height: newH };
      }

      if (drag.kind === 'text') updateTextEdit(drag.id, { rect: nextRect }, false);
      if (drag.kind === 'image') updateImageItem(drag.id, { rect: nextRect }, false);
      if (drag.kind === 'form') updateFormField(drag.id, { rect: nextRect }, false);
      if (drag.kind === 'signature') updatePlacedSignature(drag.id, { rect: nextRect }, false);
      if (drag.kind === 'annotation') updateAnnotation(drag.id, { rect: nextRect }, false);
    };

    const handleUp = () => {
      draggingObjRef.current = null;
      cropDragRef.current = null;
      setIsErasingDrag(false);
    };

    window.addEventListener('pointermove', handleMove);
    window.addEventListener('pointerup', handleUp);
    return () => {
      window.removeEventListener('pointermove', handleMove);
      window.removeEventListener('pointerup', handleUp);
    };
  }, [
    pageHeightPx,
    pageWidthPx,
    readOnly,
    updateAnnotation,
    updateFormField,
    updateImageItem,
    updatePlacedSignature,
    updateTextEdit,
  ]);

  const pageAnnotations = tab.edits.annotations.filter((a) => a.pageNumber === logicalPageNumber);
  const pageTextEdits = tab.edits.textEdits.filter((t) => t.pageNumber === logicalPageNumber);
  const pageImages = tab.edits.images.filter((i) => i.pageNumber === logicalPageNumber);
  const pageFormFields = tab.edits.formFields.filter((f) => f.pageNumber === logicalPageNumber);
  const pageSignatures = tab.edits.signatures.filter((s) => s.pageNumber === logicalPageNumber);
  const pageRedactions = tab.edits.redactions.filter((r) => r.pageNumber === logicalPageNumber);

  // Exit active text edit box cleanly on click-outside or Escape
  useEffect(() => {
    if (readOnly || !selectedTextEditId) return;
    const activeOnThisPage = pageTextEdits.find((t) => t.id === selectedTextEditId);
    if (!activeOnThisPage) return;

    const commitAndExit = () => {
      justDismissedTextRef.current = Date.now();
      if (document.activeElement instanceof HTMLElement) {
        document.activeElement.blur();
      }
      if (!activeOnThisPage.isReplacement && !activeOnThisPage.text.trim()) {
        deleteTextEdit(activeOnThisPage.id);
      }
      selectTextEdit(null);
    };

    const onWindowPointerDown = (e: PointerEvent) => {
      const target = e.target as HTMLElement | null;
      if (
        target?.closest('[data-text-edit-box="true"]') ||
        target?.closest('[data-inspector-dock="true"]') ||
        target?.closest('[data-detected-text-block="true"]')
      ) {
        return;
      }
      commitAndExit();
    };

    const onWindowKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        commitAndExit();
      }
    };

    window.addEventListener('pointerdown', onWindowPointerDown, true);
    window.addEventListener('keydown', onWindowKeyDown);
    return () => {
      window.removeEventListener('pointerdown', onWindowPointerDown, true);
      window.removeEventListener('keydown', onWindowKeyDown);
    };
  }, [deleteTextEdit, pageTextEdits, readOnly, selectTextEdit, selectedTextEditId]);

  const beginObjectDrag = (
    e: React.PointerEvent,
    kind: 'text' | 'image' | 'signature' | 'form' | 'annotation',
    id: string,
    origRect: NormalizedRect,
    mode: 'move' | 'resize',
    origPoints?: NormalizedPoint[]
  ) => {
    if (readOnly) return;
    e.stopPropagation();
    pushUndoCheckpoint();
    draggingObjRef.current = {
      kind,
      id,
      startClientX: e.clientX,
      startClientY: e.clientY,
      origRect: { ...origRect },
      origPoints: origPoints ? origPoints.map((p) => ({ ...p })) : undefined,
      mode,
    };
  };

  const needsDrawingSurface =
    !readOnly &&
    (activeTool === 'ink' ||
      activeTool === 'highlighterInk' ||
      activeTool === 'eraser' ||
      DRAG_SHAPE_TOOLS.has(activeTool) ||
      POLY_TOOLS.has(activeTool) ||
      activeTool === 'note' ||
      activeTool === 'callout' ||
      activeTool === 'stamp' ||
      activeTool === 'addText' ||
      activeTool === 'placeSignature');

  const handleSurfacePointerDown = (e: React.PointerEvent) => {
    if (readOnly || e.button !== 0 || !needsDrawingSurface) return;
    const pt = toNormalized(e.clientX, e.clientY, e.pressure || 0.5);

    if (activeTool === 'eraser') {
      setIsErasingDrag(true);
      return;
    }

    if (activeTool === 'ink' || activeTool === 'highlighterInk') {
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      setInkPoints([pt]);
      return;
    }

    if (DRAG_SHAPE_TOOLS.has(activeTool)) {
      (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
      setDragBox({ start: pt, curr: pt });
      return;
    }

    if (POLY_TOOLS.has(activeTool)) {
      setPolyPoints((prev) => [...prev, pt]);
      return;
    }

    if (activeTool === 'note' || activeTool === 'callout') {
      const id = crypto.randomUUID();
      const boxX = activeTool === 'callout' ? Math.min(0.68, pt.x + 0.08) : pt.x;
      const boxY = activeTool === 'callout' ? Math.max(0.03, pt.y - 0.05) : pt.y;
      addAnnotation({
        id,
        pageNumber: logicalPageNumber,
        kind: activeTool,
        color: toolStyle.strokeColor,
        opacity: 0.95,
        strokeWidth: 1.5,
        rect: {
          x: boxX,
          y: boxY,
          width: activeTool === 'callout' ? 0.28 : 0.04,
          height: activeTool === 'callout' ? 0.08 : 0.04,
        },
        calloutAnchor: activeTool === 'callout' ? pt : undefined,
        text: activeTool === 'callout' ? 'Ghi chú chỉ dẫn...' : 'Ghi chú mới...',
        author: authorName,
        createdAt: new Date().toISOString(),
        replies: [],
      });
      setExpandedNoteIds((prev) => new Set(prev).add(id));
      return;
    }

    if (activeTool === 'stamp') {
      addAnnotation({
        id: crypto.randomUUID(),
        pageNumber: logicalPageNumber,
        kind: 'stamp',
        color: toolStyle.strokeColor,
        opacity: 0.9,
        strokeWidth: 2.2,
        rect: {
          x: Math.max(0, pt.x - 0.12),
          y: Math.max(0, pt.y - 0.035),
          width: 0.26,
          height: 0.07,
        },
        stampPreset: toolStyle.stampPreset,
        stampImageDataUrl: toolStyle.stampImageDataUrl,
        text: toolStyle.customStampText || toolStyle.stampPreset,
        author: authorName,
        createdAt: new Date().toISOString(),
      });
      return;
    }

    if (activeTool === 'addText') {
      if (selectedTextEditId || Date.now() - justDismissedTextRef.current < 150) {
        return;
      }
      const newId = crypto.randomUUID();
      addTextEdit({
        id: newId,
        pageNumber: logicalPageNumber,
        isReplacement: false,
        text: lang === 'vi' ? 'Văn bản Tiếng Việt mới' : 'New Vector Text',
        rect: {
          x: Math.min(0.64, pt.x),
          y: Math.min(0.88, pt.y),
          width: 0.36,
          height: 0.06,
        },
        fontFamily: toolStyle.fontFamily,
        fontSize: toolStyle.fontSize,
        bold: toolStyle.bold,
        italic: toolStyle.italic,
        underline: toolStyle.underline,
        strikethrough: toolStyle.strikethrough,
        color: toolStyle.textColor || '#0F172A',
        backgroundColor: toolStyle.textBackgroundColor || 'transparent',
        borderColor: toolStyle.textBorderColor || '#D4933E',
        borderWidth: toolStyle.textBorderWidth || 0,
        padding: toolStyle.textPadding ?? 2,
        opacity: toolStyle.opacity ?? 1,
        rotation: toolStyle.textRotation || 0,
        align: toolStyle.align,
        lineHeight: toolStyle.lineHeight || 1.28,
        letterSpacing: toolStyle.letterSpacing || 0,
        textTransform: toolStyle.textTransform || 'none',
      });
      setNewlyAddedTextId(newId);
      setRightDock(true, 'properties');
      return;
    }

    if (activeTool === 'placeSignature' && activeSignatureToPlace) {
      addPlacedSignature({
        id: crypto.randomUUID(),
        pageNumber: logicalPageNumber,
        signatureId: activeSignatureToPlace.id,
        dataUrl: activeSignatureToPlace.dataUrl,
        rect: {
          x: Math.max(0, pt.x - 0.12),
          y: Math.max(0, pt.y - 0.045),
          width: 0.25,
          height: 0.09,
        },
        signerName: activeSignatureToPlace.label,
        timestamp: new Date().toLocaleDateString('vi-VN'),
        showMetadataBadge: activeSignatureToPlace.showMetadataBadge !== false,
      });
      setActiveSignatureToPlace(null);
    }
  };

  const handleSurfacePointerMove = (e: React.PointerEvent) => {
    if (readOnly) return;
    if (inkPoints) {
      const pt = toNormalized(e.clientX, e.clientY, e.pressure || 0.5);
      setInkPoints((prev) => (prev ? [...prev, pt] : [pt]));
    } else if (dragBox) {
      const pt = toNormalized(e.clientX, e.clientY);
      setDragBox((prev) => (prev ? { ...prev, curr: pt } : null));
    }
  };

  const handleSurfacePointerUp = () => {
    if (readOnly) return;
    setIsErasingDrag(false);

    if (inkPoints && inkPoints.length > 1) {
      addAnnotation({
        id: crypto.randomUUID(),
        pageNumber: logicalPageNumber,
        kind: 'ink',
        color: toolStyle.strokeColor,
        opacity: activeTool === 'highlighterInk' ? 0.38 : toolStyle.opacity,
        strokeWidth:
          activeTool === 'highlighterInk'
            ? Math.max(10, toolStyle.strokeWidth * 3)
            : toolStyle.strokeWidth,
        points: inkPoints,
        author: authorName,
        createdAt: new Date().toISOString(),
      });
    }
    setInkPoints(null);

    if (dragBox) {
      const x = Math.min(dragBox.start.x, dragBox.curr.x);
      const y = Math.min(dragBox.start.y, dragBox.curr.y);
      const w = Math.abs(dragBox.curr.x - dragBox.start.x);
      const h = Math.abs(dragBox.curr.y - dragBox.start.y);

      if (w > 0.008 || h > 0.008) {
        if (activeTool === 'rect' || activeTool === 'ellipse') {
          addAnnotation({
            id: crypto.randomUUID(),
            pageNumber: logicalPageNumber,
            kind: activeTool,
            color: toolStyle.strokeColor,
            fillColor: toolStyle.fillColor,
            opacity: toolStyle.opacity,
            strokeWidth: toolStyle.strokeWidth,
            dashed: toolStyle.dashed,
            rect: { x, y, width: w, height: h },
            author: authorName,
            createdAt: new Date().toISOString(),
          });
        } else if (activeTool === 'line' || activeTool === 'arrow') {
          addAnnotation({
            id: crypto.randomUUID(),
            pageNumber: logicalPageNumber,
            kind: activeTool,
            color: toolStyle.strokeColor,
            opacity: toolStyle.opacity,
            strokeWidth: toolStyle.strokeWidth,
            dashed: toolStyle.dashed,
            points: [dragBox.start, dragBox.curr],
            author: authorName,
            createdAt: new Date().toISOString(),
          });
        } else if (activeTool === 'measureDistance') {
          const pts = [dragBox.start, dragBox.curr];
          const res = formatMeasurementLabel(
            'distance',
            pts,
            pageWidthPt,
            pageHeightPt,
            toolStyle.measureUnit,
            toolStyle.measureScaleFactor
          );
          addAnnotation({
            id: crypto.randomUUID(),
            pageNumber: logicalPageNumber,
            kind: 'measurement',
            measureKind: 'distance',
            measureUnit: toolStyle.measureUnit,
            measureValue: res.value,
            text: res.formatted,
            color: '#D4933E',
            opacity: 1,
            strokeWidth: 2,
            points: pts,
            author: authorName,
            createdAt: new Date().toISOString(),
          });
        } else if (activeTool === 'redactArea') {
          addRedactionMark({
            id: crypto.randomUUID(),
            pageNumber: logicalPageNumber,
            rect: { x, y, width: w, height: h },
            overlayText: toolStyle.redactionOverlayText || '[MẬT]',
            fillColor: toolStyle.redactionFillColor || '#141210',
            textColor: '#E2E8F0',
          });
        } else if (activeTool.startsWith('form')) {
          const typeMap = {
            formText: 'text',
            formCheckbox: 'checkbox',
            formDropdown: 'dropdown',
            formSignature: 'signature',
          } as const;
          const fieldType = typeMap[activeTool as keyof typeof typeMap] || 'text';
          addFormField({
            id: crypto.randomUUID(),
            pageNumber: logicalPageNumber,
            type: fieldType,
            name: `${fieldType}_${pageFormFields.length + 1}`,
            rect: {
              x,
              y,
              width: fieldType === 'checkbox' ? Math.max(0.032, w) : Math.max(0.14, w),
              height: fieldType === 'checkbox' ? Math.max(0.025, h) : Math.max(0.036, h),
            },
            value:
              fieldType === 'checkbox'
                ? false
                : fieldType === 'dropdown'
                ? 'Lựa chọn 1'
                : '',
            options: fieldType === 'dropdown' ? ['Lựa chọn 1', 'Lựa chọn 2', 'Lựa chọn 3'] : undefined,
          });
          setRightDock(true, 'properties');
        }
      }
      setDragBox(null);
    }
  };

  const handleFinishPolygon = () => {
    if (readOnly) return;
    if (polyPoints.length < 2) {
      setPolyPoints([]);
      return;
    }
    if (activeTool === 'polygon') {
      addAnnotation({
        id: crypto.randomUUID(),
        pageNumber: logicalPageNumber,
        kind: 'polygon',
        color: toolStyle.strokeColor,
        fillColor: toolStyle.fillColor,
        opacity: toolStyle.opacity,
        strokeWidth: toolStyle.strokeWidth,
        points: polyPoints,
        author: authorName,
        createdAt: new Date().toISOString(),
      });
    } else if (activeTool === 'measurePerimeter' || activeTool === 'measureArea') {
      const mKind = activeTool === 'measureArea' ? 'area' : 'perimeter';
      const res = formatMeasurementLabel(
        mKind,
        polyPoints,
        pageWidthPt,
        pageHeightPt,
        toolStyle.measureUnit,
        toolStyle.measureScaleFactor
      );
      addAnnotation({
        id: crypto.randomUUID(),
        pageNumber: logicalPageNumber,
        kind: 'measurement',
        measureKind: mKind,
        measureUnit: toolStyle.measureUnit,
        measureValue: res.value,
        text: res.formatted,
        color: mKind === 'area' ? '#6F84A3' : '#D4933E',
        opacity: 1,
        strokeWidth: 2,
        points: polyPoints,
        author: authorName,
        createdAt: new Date().toISOString(),
      });
    }
    setPolyPoints([]);
  };

  const startReplacingExistingBlock = (block: DetectedTextBlock) => {
    if (readOnly) return;
    const bgHex = sampleBackgroundHexFromCanvas(
      canvasRef.current,
      Math.max(0, block.rect.x - 0.004),
      block.rect.y + block.rect.height * 0.5
    );
    const fgHex = sampleTextForegroundHexFromCanvas(canvasRef.current, block.rect, bgHex);
    const newId = crypto.randomUUID();
    addTextEdit({
      id: newId,
      pageNumber: logicalPageNumber,
      isReplacement: true,
      originalText: block.text,
      text: block.text,
      rect: {
        x: block.rect.x,
        y: block.rect.y,
        width: Math.max(block.rect.width + 0.05, 0.18),
        height: Math.max(block.rect.height + 0.01, 0.032),
      },
      fontFamily: block.fontFamily,
      fontSize: block.fontSizePt,
      bold: block.bold,
      italic: block.italic,
      underline: false,
      strikethrough: false,
      color: fgHex,
      backgroundColor: bgHex,
      borderColor: '#D4933E',
      borderWidth: 0,
      padding: 1,
      opacity: 1,
      rotation: 0,
      align: 'left',
      lineHeight: 1.22,
      letterSpacing: 0,
      textTransform: 'none',
    });
    setNewlyAddedTextId(newId);
    setRightDock(true, 'properties');
  };

  // Ensure any system/imported fonts used in text boxes on this page are loaded into document.fonts
  const textFontKey = pageTextEdits.map((t) => t.fontFamily).join('|');
  useEffect(() => {
    const uniqueFamilies = new Set(pageTextEdits.map((t) => t.fontFamily));
    uniqueFamilies.forEach((ff) => {
      void ensureFontLoadedForDisplay(ff);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [textFontKey]);

  const toggleNoteExpanded = (id: string) => {
    setExpandedNoteIds((prev) => {
      const next = new Set(prev);
      if (next.has(id)) next.delete(id);
      else next.add(id);
      return next;
    });
  };

  return (
    <div className="absolute inset-0 z-20 pointer-events-none">
      {/* SVG Layer: Annotations, Freehand Ink, Shapes, Callout Arrows, Measurements */}
      <svg
        width={pageWidthPx}
        height={pageHeightPx}
        viewBox={`0 0 ${pageWidthPx} ${pageHeightPx}`}
        onPointerDown={handleSurfacePointerDown}
        onPointerMove={handleSurfacePointerMove}
        onPointerUp={handleSurfacePointerUp}
        onDoubleClick={handleFinishPolygon}
        className="absolute inset-0 w-full h-full"
        style={{
          pointerEvents: needsDrawingSurface ? 'auto' : 'none',
          cursor: needsDrawingSurface ? 'crosshair' : 'default',
        }}
      >
        <defs>
          <pattern
            id={`redactHatch_${logicalPageNumber}`}
            width="8"
            height="8"
            patternTransform="rotate(45 0 0)"
            patternUnits="userSpaceOnUse"
          >
            <line x1="0" y1="0" x2="0" y2="8" stroke="#F43F5E" strokeWidth="1.5" strokeOpacity="0.45" />
          </pattern>
        </defs>

        {/* Committed Annotations */}
        {pageAnnotations.map((ann) => {
          if (ann.isNativeImported) return null; // Native annotations are already drawn by PDF.js canvas
          const isSelected = !readOnly && ann.id === selectedAnnotationId;
          const onAnnClick = (e: React.MouseEvent) => {
            if (readOnly) return;
            e.stopPropagation();
            if (activeTool === 'eraser') {
              deleteAnnotation(ann.id);
            } else {
              selectAnnotation(ann.id);
              setRightDock(true, 'properties');
            }
          };
          const onAnnEnter = () => {
            if (!readOnly && activeTool === 'eraser' && isErasingDrag) {
              deleteAnnotation(ann.id);
            }
          };

          if (ann.kind === 'highlight' && ann.rects) {
            return (
              <g
                key={ann.id}
                onClick={onAnnClick}
                onPointerEnter={onAnnEnter}
                className={readOnly ? 'pointer-events-none' : 'pointer-events-auto cursor-pointer'}
              >
                {ann.rects.map((r, i) => (
                  <rect
                    key={i}
                    x={r.x * pageWidthPx}
                    y={r.y * pageHeightPx}
                    width={r.width * pageWidthPx}
                    height={r.height * pageHeightPx}
                    fill={ann.color}
                    fillOpacity={ann.opacity}
                    rx={2}
                    stroke={isSelected ? '#D4933E' : undefined}
                    strokeWidth={isSelected ? 1.5 : 0}
                  />
                ))}
              </g>
            );
          }

          if (
            (ann.kind === 'underline' || ann.kind === 'squiggly' || ann.kind === 'strikethrough') &&
            ann.rects
          ) {
            return (
              <g
                key={ann.id}
                onClick={onAnnClick}
                onPointerEnter={onAnnEnter}
                className={readOnly ? 'pointer-events-none' : 'pointer-events-auto cursor-pointer'}
              >
                {ann.rects.map((r, i) => {
                  const y =
                    ann.kind === 'strikethrough'
                      ? (r.y + r.height * 0.5) * pageHeightPx
                      : (r.y + r.height) * pageHeightPx;
                  return (
                    <line
                      key={i}
                      x1={r.x * pageWidthPx}
                      y1={y}
                      x2={(r.x + r.width) * pageWidthPx}
                      y2={y}
                      stroke={ann.color}
                      strokeWidth={Math.max(1.8, ann.strokeWidth * 0.8)}
                      strokeDasharray={ann.kind === 'squiggly' ? '3 2' : undefined}
                      strokeOpacity={ann.opacity}
                    />
                  );
                })}
              </g>
            );
          }

          if (ann.kind === 'ink' && ann.points) {
            return (
              <path
                key={ann.id}
                d={pointsToSmoothSvgPath(ann.points, pageWidthPx, pageHeightPx)}
                fill="none"
                stroke={ann.color}
                strokeWidth={ann.strokeWidth * tab.zoom}
                strokeLinecap="round"
                strokeLinejoin="round"
                strokeOpacity={ann.opacity}
                onClick={onAnnClick}
                onPointerEnter={onAnnEnter}
                filter={isSelected ? 'drop-shadow(0 0 3px rgba(212,147,62,0.7))' : undefined}
                className={readOnly ? 'pointer-events-none' : 'pointer-events-auto cursor-pointer'}
              />
            );
          }

          if (ann.kind === 'rect' && ann.rect) {
            return (
              <g key={ann.id}>
                <rect
                  x={ann.rect.x * pageWidthPx}
                  y={ann.rect.y * pageHeightPx}
                  width={ann.rect.width * pageWidthPx}
                  height={ann.rect.height * pageHeightPx}
                  stroke={ann.color}
                  strokeWidth={ann.strokeWidth}
                  strokeDasharray={ann.dashed ? '6 4' : undefined}
                  fill={ann.fillColor || 'transparent'}
                  fillOpacity={0.22}
                  strokeOpacity={ann.opacity}
                  onClick={onAnnClick}
                  onPointerEnter={onAnnEnter}
                  onPointerDown={(e) => {
                    if (!readOnly && activeTool !== 'eraser' && isSelected) {
                      beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'move');
                    }
                  }}
                  className={
                    readOnly
                      ? 'pointer-events-none'
                      : `pointer-events-auto ${isSelected ? 'cursor-move' : 'cursor-pointer'}`
                  }
                  filter={isSelected ? 'drop-shadow(0 0 3px rgba(212,147,62,0.7))' : undefined}
                />
                {isSelected && (
                  <circle
                    cx={(ann.rect.x + ann.rect.width) * pageWidthPx}
                    cy={(ann.rect.y + ann.rect.height) * pageHeightPx}
                    r={6}
                    fill="#D4933E"
                    stroke="#141210"
                    strokeWidth={2}
                    onPointerDown={(e) =>
                      beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'resize')
                    }
                    className="pointer-events-auto cursor-nwse-resize"
                  />
                )}
              </g>
            );
          }

          if (ann.kind === 'ellipse' && ann.rect) {
            return (
              <g key={ann.id}>
                <ellipse
                  cx={(ann.rect.x + ann.rect.width / 2) * pageWidthPx}
                  cy={(ann.rect.y + ann.rect.height / 2) * pageHeightPx}
                  rx={(ann.rect.width / 2) * pageWidthPx}
                  ry={(ann.rect.height / 2) * pageHeightPx}
                  stroke={ann.color}
                  strokeWidth={ann.strokeWidth}
                  strokeDasharray={ann.dashed ? '6 4' : undefined}
                  fill={ann.fillColor || 'transparent'}
                  fillOpacity={0.22}
                  strokeOpacity={ann.opacity}
                  onClick={onAnnClick}
                  onPointerEnter={onAnnEnter}
                  onPointerDown={(e) => {
                    if (!readOnly && activeTool !== 'eraser' && isSelected) {
                      beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'move');
                    }
                  }}
                  filter={isSelected ? 'drop-shadow(0 0 3px rgba(212,147,62,0.7))' : undefined}
                  className={
                    readOnly
                      ? 'pointer-events-none'
                      : `pointer-events-auto ${isSelected ? 'cursor-move' : 'cursor-pointer'}`
                  }
                />
                {isSelected && (
                  <circle
                    cx={(ann.rect.x + ann.rect.width) * pageWidthPx}
                    cy={(ann.rect.y + ann.rect.height) * pageHeightPx}
                    r={6}
                    fill="#D4933E"
                    stroke="#141210"
                    strokeWidth={2}
                    onPointerDown={(e) =>
                      beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'resize')
                    }
                    className="pointer-events-auto cursor-nwse-resize"
                  />
                )}
              </g>
            );
          }

          if ((ann.kind === 'line' || ann.kind === 'arrow') && ann.points && ann.points.length >= 2) {
            const p1 = ann.points[0];
            const p2 = ann.points[ann.points.length - 1];
            const x1 = p1.x * pageWidthPx;
            const y1 = p1.y * pageHeightPx;
            const x2 = p2.x * pageWidthPx;
            const y2 = p2.y * pageHeightPx;
            const angle = Math.atan2(y2 - y1, x2 - x1);
            const headLen = 12;
            const ax1 = x2 - headLen * Math.cos(angle - Math.PI / 6);
            const ay1 = y2 - headLen * Math.sin(angle - Math.PI / 6);
            const ax2 = x2 - headLen * Math.cos(angle + Math.PI / 6);
            const ay2 = y2 - headLen * Math.sin(angle + Math.PI / 6);

            return (
              <g
                key={ann.id}
                onClick={onAnnClick}
                onPointerEnter={onAnnEnter}
                onPointerDown={(e) => {
                  if (!readOnly && activeTool !== 'eraser' && isSelected) {
                    beginObjectDrag(
                      e,
                      'annotation',
                      ann.id,
                      { x: 0, y: 0, width: 1, height: 1 },
                      'move',
                      ann.points
                    );
                  }
                }}
                filter={isSelected ? 'drop-shadow(0 0 3px rgba(212,147,62,0.7))' : undefined}
                className={
                  readOnly
                    ? 'pointer-events-none'
                    : `pointer-events-auto ${isSelected ? 'cursor-move' : 'cursor-pointer'}`
                }
              >
                {/* Wide invisible hit target for easy selection */}
                <line x1={x1} y1={y1} x2={x2} y2={y2} stroke="transparent" strokeWidth={12} />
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
                    points={`${ax1},${ay1} ${x2},${y2} ${ax2},${ay2}`}
                    fill="none"
                    stroke={ann.color}
                    strokeWidth={ann.strokeWidth}
                  />
                )}
              </g>
            );
          }

          if (ann.kind === 'callout' && ann.rect && ann.calloutAnchor) {
            const x1 = ann.rect.x * pageWidthPx;
            const y1 = (ann.rect.y + 0.02) * pageHeightPx;
            const x2 = ann.calloutAnchor.x * pageWidthPx;
            const y2 = ann.calloutAnchor.y * pageHeightPx;
            const angle = Math.atan2(y2 - y1, x2 - x1);
            const hl = 10;
            return (
              <g key={`${ann.id}_leader`} className="pointer-events-none">
                <line x1={x1} y1={y1} x2={x2} y2={y2} stroke={ann.color} strokeWidth={1.8} />
                <polyline
                  points={`${x2 - hl * Math.cos(angle - Math.PI / 6)},${y2 - hl * Math.sin(angle - Math.PI / 6)} ${x2},${y2} ${x2 - hl * Math.cos(angle + Math.PI / 6)},${y2 - hl * Math.sin(angle + Math.PI / 6)}`}
                  fill="none"
                  stroke={ann.color}
                  strokeWidth={1.8}
                />
              </g>
            );
          }

          if ((ann.kind === 'polygon' || ann.kind === 'measurement') && ann.points && ann.points.length >= 2) {
            const ptsStr = ann.points
              .map((p) => `${(p.x * pageWidthPx).toFixed(1)},${(p.y * pageHeightPx).toFixed(1)}`)
              .join(' ');
            const isClosed = ann.kind === 'polygon' || ann.measureKind === 'area';
            const mid = ann.points[Math.floor(ann.points.length / 2)];
            return (
              <g
                key={ann.id}
                onClick={onAnnClick}
                onPointerEnter={onAnnEnter}
                filter={isSelected ? 'drop-shadow(0 0 3px rgba(212,147,62,0.7))' : undefined}
                className={readOnly ? 'pointer-events-none' : 'pointer-events-auto cursor-pointer'}
              >
                {isClosed ? (
                  <polygon
                    points={ptsStr}
                    fill={ann.color}
                    fillOpacity={0.14}
                    stroke={ann.color}
                    strokeWidth={ann.strokeWidth}
                  />
                ) : (
                  <polyline
                    points={ptsStr}
                    fill="none"
                    stroke={ann.color}
                    strokeWidth={ann.strokeWidth}
                  />
                )}
                {ann.points.map((p, idx) => (
                  <circle
                    key={idx}
                    cx={p.x * pageWidthPx}
                    cy={p.y * pageHeightPx}
                    r={3.5}
                    fill="#141210"
                    stroke={ann.color}
                    strokeWidth={1.8}
                  />
                ))}
                {ann.kind === 'measurement' && ann.text && (
                  <g transform={`translate(${mid.x * pageWidthPx}, ${mid.y * pageHeightPx - 14})`}>
                    <rect
                      x={-Math.max(40, ann.text.length * 4)}
                      y={-11}
                      width={Math.max(80, ann.text.length * 8)}
                      height={20}
                      rx={6}
                      fill="#141210"
                      fillOpacity={0.9}
                      stroke={ann.color}
                      strokeWidth={1}
                    />
                    <text
                      x={0}
                      y={3}
                      textAnchor="middle"
                      fill="#E2E8F0"
                      fontSize={11}
                      fontFamily="JetBrains Mono, monospace"
                      fontWeight={600}
                    >
                      {ann.text}
                    </text>
                  </g>
                )}
              </g>
            );
          }

          return null;
        })}

        {/* Active Live Ink Stroke */}
        {!readOnly && inkPoints && inkPoints.length > 1 && (
          <path
            d={pointsToSmoothSvgPath(inkPoints, pageWidthPx, pageHeightPx)}
            fill="none"
            stroke={toolStyle.strokeColor}
            strokeWidth={
              (activeTool === 'highlighterInk'
                ? Math.max(10, toolStyle.strokeWidth * 3)
                : toolStyle.strokeWidth) * tab.zoom
            }
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeOpacity={activeTool === 'highlighterInk' ? 0.38 : toolStyle.opacity}
          />
        )}

        {/* Active Live Drag Shape / Distance / Redaction Box */}
        {!readOnly && dragBox && (
          <>
            {activeTool === 'line' || activeTool === 'arrow' || activeTool === 'measureDistance' ? (
              <g>
                <line
                  x1={dragBox.start.x * pageWidthPx}
                  y1={dragBox.start.y * pageHeightPx}
                  x2={dragBox.curr.x * pageWidthPx}
                  y2={dragBox.curr.y * pageHeightPx}
                  stroke="#D4933E"
                  strokeWidth={2}
                  strokeDasharray="4 3"
                />
                {activeTool === 'measureDistance' && (
                  <text
                    x={((dragBox.start.x + dragBox.curr.x) / 2) * pageWidthPx}
                    y={((dragBox.start.y + dragBox.curr.y) / 2) * pageHeightPx - 8}
                    fill="#B6711C"
                    fontSize={12}
                    fontFamily="JetBrains Mono, monospace"
                    fontWeight={700}
                  >
                    {
                      formatMeasurementLabel(
                        'distance',
                        [dragBox.start, dragBox.curr],
                        pageWidthPt,
                        pageHeightPt,
                        toolStyle.measureUnit,
                        toolStyle.measureScaleFactor
                      ).formatted
                    }
                  </text>
                )}
              </g>
            ) : (
              <rect
                x={Math.min(dragBox.start.x, dragBox.curr.x) * pageWidthPx}
                y={Math.min(dragBox.start.y, dragBox.curr.y) * pageHeightPx}
                width={Math.abs(dragBox.curr.x - dragBox.start.x) * pageWidthPx}
                height={Math.abs(dragBox.curr.y - dragBox.start.y) * pageHeightPx}
                fill={
                  activeTool === 'redactArea'
                    ? `url(#redactHatch_${logicalPageNumber})`
                    : 'rgba(212,147,62,0.16)'
                }
                stroke={activeTool === 'redactArea' ? '#F43F5E' : '#D4933E'}
                strokeWidth={1.8}
                strokeDasharray="5 3"
              />
            )}
          </>
        )}

        {/* Active Live Polygon / Perimeter / Area Points */}
        {!readOnly && polyPoints.length > 0 && (
          <g>
            <polyline
              points={polyPoints.map((p) => `${p.x * pageWidthPx},${p.y * pageHeightPx}`).join(' ')}
              fill="none"
              stroke="#D4933E"
              strokeWidth={2}
              strokeDasharray="4 3"
            />
            {polyPoints.map((p, idx) => (
              <circle key={idx} cx={p.x * pageWidthPx} cy={p.y * pageHeightPx} r={4} fill="#D4933E" />
            ))}
          </g>
        )}
      </svg>

      {/* Direct Existing Text Detection Highlights (Edit Existing Text Mode) */}
      {!readOnly &&
        activeTool === 'editText' &&
        detectedBlocks.map((blk) => (
          <div
            key={blk.id}
            data-detected-text-block="true"
            onClick={() => startReplacingExistingBlock(blk)}
            title={lang === 'vi' ? `Nhấp để sửa: "${blk.text}"` : `Click to edit: "${blk.text}"`}
            style={{
              left: `${blk.rect.x * 100}%`,
              top: `${blk.rect.y * 100}%`,
              width: `${blk.rect.width * 100}%`,
              height: `${blk.rect.height * 100}%`,
            }}
            className="absolute pointer-events-auto border border-dashed border-[var(--border-accent)] hover:border-[var(--accent-primary)] hover:bg-[var(--accent-primary-bg)] rounded-[2px] cursor-text"
          />
        ))}

      {/* Editable Vector Text Overlays */}
      {pageTextEdits.map((te) => {
        const isSelected = !readOnly && selectedTextEditId === te.id;
        const hasBg = te.backgroundColor && te.backgroundColor !== 'transparent';
        const hasBorder = (te.borderWidth || 0) > 0;
        const cssTransform =
          te.textTransform && te.textTransform !== 'none' ? te.textTransform : undefined;

        return (
          <div
            key={te.id}
            data-text-edit-box="true"
            onPointerDown={(e) => !readOnly && e.stopPropagation()}
            onClick={(e) => {
              if (readOnly) return;
              e.stopPropagation();
              selectTextEdit(te.id);
            }}
            style={{
              left: `${te.rect.x * 100}%`,
              top: `${te.rect.y * 100}%`,
              width: `${te.rect.width * 100}%`,
              minHeight: `${te.rect.height * 100}%`,
              transform: te.rotation ? `rotate(${te.rotation}deg)` : undefined,
              transformOrigin: 'center center',
              opacity: te.opacity ?? 1,
            }}
            className={`group absolute rounded-[4px] z-25 transition-shadow ${
              readOnly
                ? 'pointer-events-none'
                : isSelected
                ? 'pointer-events-auto ring-2 ring-[var(--accent-primary)]'
                : 'pointer-events-auto ring-0 hover:ring-1 hover:ring-dashed hover:ring-[var(--border-accent)]'
            }`}
          >
            {isSelected && (
              <div
                onMouseDown={(e) => e.stopPropagation()}
                className={`glass-modal absolute ${
                  te.rect.y < 0.1 ? 'top-full mt-1.5' : '-top-10'
                } ${
                  te.rect.x > 0.55 ? 'right-0' : 'left-0'
                } flex items-center gap-1 px-1.5 py-1 rounded-xl text-[11px] text-[var(--chrome-platinum)] whitespace-nowrap z-35 animate-glass-in`}
              >
                <div
                  onPointerDown={(e) => beginObjectDrag(e, 'text', te.id, te.rect, 'move')}
                  title={lang === 'vi' ? 'Kéo để di chuyển khối chữ' : 'Drag to move text box'}
                  className="flex items-center gap-0.5 px-1 py-0.5 rounded-md bg-[var(--surface-subtle)] hover:bg-[var(--accent-primary-bg)] cursor-move text-[var(--accent-primary)]"
                >
                  <GripVertical className="w-3 h-3" />
                  <span className="text-[10px] font-semibold">
                    {te.isReplacement ? (lang === 'vi' ? 'Sửa' : 'Edit') : 'Text'}
                  </span>
                </div>

                <FontPicker
                  variant="compact"
                  value={te.fontFamily}
                  onChange={(ff) => updateTextEdit(te.id, { fontFamily: ff })}
                />

                <div className="flex items-center bg-[var(--surface-input)] border border-[var(--border-hairline)] rounded-md">
                  <button
                    type="button"
                    onClick={() => updateTextEdit(te.id, { fontSize: Math.max(6, te.fontSize - 1) })}
                    className="px-1.5 py-0.5 hover:text-[var(--accent-primary)]"
                  >
                    -
                  </button>
                  <span className="px-1 font-mono text-[10px] text-[var(--accent-primary)]">
                    {Math.round(te.fontSize)}
                  </span>
                  <button
                    type="button"
                    onClick={() =>
                      updateTextEdit(te.id, { fontSize: Math.min(144, te.fontSize + 1) })
                    }
                    className="px-1.5 py-0.5 hover:text-[var(--accent-primary)]"
                  >
                    +
                  </button>
                </div>

                <button
                  type="button"
                  onClick={() => updateTextEdit(te.id, { bold: !te.bold })}
                  className={`w-5 h-5 rounded flex items-center justify-center font-bold ${
                    te.bold ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)]' : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  B
                </button>
                <button
                  type="button"
                  onClick={() => updateTextEdit(te.id, { italic: !te.italic })}
                  className={`w-5 h-5 rounded flex items-center justify-center italic ${
                    te.italic ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)]' : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  I
                </button>
                <button
                  type="button"
                  onClick={() => updateTextEdit(te.id, { underline: !te.underline })}
                  className={`w-5 h-5 rounded flex items-center justify-center underline ${
                    te.underline ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)]' : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  U
                </button>
                <button
                  type="button"
                  onClick={() => updateTextEdit(te.id, { strikethrough: !te.strikethrough })}
                  className={`w-5 h-5 rounded flex items-center justify-center line-through ${
                    te.strikethrough ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)]' : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  S
                </button>

                <div className="w-px h-3.5 bg-[var(--border-hairline)] mx-0.5" />

                <button
                  type="button"
                  onClick={() => updateTextEdit(te.id, { align: 'left' })}
                  className={`w-5 h-5 rounded flex items-center justify-center ${
                    te.align === 'left' ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)]' : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  <AlignLeft className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => updateTextEdit(te.id, { align: 'center' })}
                  className={`w-5 h-5 rounded flex items-center justify-center ${
                    te.align === 'center' ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)]' : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  <AlignCenter className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() => updateTextEdit(te.id, { align: 'right' })}
                  className={`w-5 h-5 rounded flex items-center justify-center ${
                    te.align === 'right' ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)]' : 'hover:bg-[var(--surface-hover)]'
                  }`}
                >
                  <AlignRight className="w-3 h-3" />
                </button>

                <div className="w-px h-3.5 bg-white/15 mx-0.5" />

                <input
                  type="color"
                  value={te.color}
                  onFocus={() => pushUndoCheckpoint()}
                  onChange={(e) => updateTextEdit(te.id, { color: e.target.value }, false)}
                  className="w-4 h-4 rounded cursor-pointer bg-transparent border-0"
                />

                <button
                  type="button"
                  onClick={() =>
                    addTextEdit({
                      ...te,
                      id: crypto.randomUUID(),
                      isReplacement: false,
                      rect: {
                        ...te.rect,
                        x: Math.min(0.75, te.rect.x + 0.025),
                        y: Math.min(0.9, te.rect.y + 0.03),
                      },
                    })
                  }
                  className="p-0.5 hover:text-[var(--accent-primary)]"
                >
                  <CopyPlus className="w-3 h-3" />
                </button>

                {te.isReplacement && te.originalText !== undefined && (
                  <button
                    type="button"
                    onClick={() => updateTextEdit(te.id, { text: te.originalText })}
                    className="p-0.5 text-amber-300 hover:text-amber-200"
                  >
                    <RotateCcw className="w-3 h-3" />
                  </button>
                )}

                <button
                  type="button"
                  onClick={() => {
                    if (document.activeElement instanceof HTMLElement) {
                      document.activeElement.blur();
                    }
                    if (!te.isReplacement && !te.text.trim()) {
                      deleteTextEdit(te.id);
                    }
                    selectTextEdit(null);
                  }}
                  className="p-0.5 text-emerald-400 hover:text-emerald-200"
                >
                  <Check className="w-3.5 h-3.5" />
                </button>

                <button
                  type="button"
                  onClick={() => deleteTextEdit(te.id)}
                  className="p-0.5 text-rose-400 hover:text-rose-200"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              </div>
            )}

            <div
              className="minpdf-text-edit-box w-full h-full rounded-[3px]"
              style={{
                backgroundColor: hasBg ? te.backgroundColor : 'transparent',
                border: hasBorder
                  ? `${te.borderWidth}px solid ${te.borderColor || '#D4933E'}`
                  : undefined,
                padding: te.padding ? `${te.padding * tab.zoom}px` : undefined,
              }}
            >
              <textarea
                ref={(node) => {
                  if (node && newlyAddedTextId === te.id && !readOnly) {
                    node.focus();
                    node.select();
                    setNewlyAddedTextId(null);
                  }
                }}
                readOnly={readOnly}
                value={te.text}
                onFocus={() => {
                  if (readOnly) return;
                  pushUndoCheckpoint();
                  selectTextEdit(te.id);
                }}
                onChange={(e) => updateTextEdit(te.id, { text: e.target.value }, false)}
                rows={Math.max(1, te.text.split('\n').length)}
                style={{
                  fontFamily: resolveCssFontFamily(te.fontFamily),
                  fontSize: `${te.fontSize * tab.zoom}px`,
                  fontWeight: te.bold ? 700 : 400,
                  fontStyle: te.italic ? 'italic' : 'normal',
                  textDecoration: [
                    te.underline ? 'underline' : '',
                    te.strikethrough ? 'line-through' : '',
                  ]
                    .filter(Boolean)
                    .join(' '),
                  color: te.color,
                  lineHeight: te.lineHeight,
                  letterSpacing: te.letterSpacing ? `${te.letterSpacing * tab.zoom}px` : undefined,
                  textAlign: te.align,
                  textTransform: cssTransform,
                }}
                className="w-full h-full bg-transparent resize-none focus:outline-none p-0.5 overflow-hidden block"
              />
            </div>

            {isSelected && (
              <div
                onPointerDown={(e) => beginObjectDrag(e, 'text', te.id, te.rect, 'resize')}
                className="absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 rounded-full bg-[var(--accent-primary)] border-2 border-[var(--bg-obsidian-void)] cursor-nwse-resize"
              />
            )}
          </div>
        );
      })}

      {/* Quick Selection Floating Bar (flips downward near top edge) */}
      {!readOnly && quickSelection && (
        <div
          style={{
            left: `${quickSelection.anchorX * 100}%`,
            top: `${quickSelection.anchorY * 100}%`,
          }}
          onMouseDown={(e) => e.preventDefault()}
          className={`glass-modal absolute -translate-x-1/2 ${
            quickSelection.anchorY < 0.1 ? 'mt-5' : '-translate-y-full -mt-2'
          } rounded-2xl px-1.5 py-1 flex items-center gap-1 pointer-events-auto z-35 animate-glass-in`}
        >
          <button
            onClick={() => {
              addAnnotation({
                id: crypto.randomUUID(),
                pageNumber: logicalPageNumber,
                kind: 'highlight',
                color: '#F59E0B',
                opacity: 0.38,
                strokeWidth: 2,
                rects: quickSelection.rects,
                text: quickSelection.text,
                author: authorName,
                createdAt: new Date().toISOString(),
                replies: [],
              });
              window.getSelection()?.removeAllRanges();
              setQuickSelection(null);
            }}
            className="glass-pill-btn px-2 py-1 rounded-xl text-[11px] text-amber-300"
          >
            <Highlighter className="w-3.5 h-3.5" />
            <span>Highlight</span>
          </button>
          <button
            onClick={() => {
              addAnnotation({
                id: crypto.randomUUID(),
                pageNumber: logicalPageNumber,
                kind: 'underline',
                color: '#D4933E',
                opacity: 0.95,
                strokeWidth: 2.2,
                rects: quickSelection.rects,
                text: quickSelection.text,
                author: authorName,
                createdAt: new Date().toISOString(),
                replies: [],
              });
              window.getSelection()?.removeAllRanges();
              setQuickSelection(null);
            }}
            className="glass-pill-btn px-2 py-1 rounded-xl text-[11px] text-[var(--accent-primary)]"
          >
            <Underline className="w-3.5 h-3.5" />
            <span>{lang === 'vi' ? 'Gạch chân' : 'Underline'}</span>
          </button>
          <button
            onClick={() => {
              addAnnotation({
                id: crypto.randomUUID(),
                pageNumber: logicalPageNumber,
                kind: 'strikethrough',
                color: '#F43F5E',
                opacity: 0.95,
                strokeWidth: 2,
                rects: quickSelection.rects,
                text: quickSelection.text,
                author: authorName,
                createdAt: new Date().toISOString(),
                replies: [],
              });
              window.getSelection()?.removeAllRanges();
              setQuickSelection(null);
            }}
            className="glass-pill-btn px-2 py-1 rounded-xl text-[11px] text-rose-300"
          >
            <Strikethrough className="w-3.5 h-3.5" />
          </button>
          <button
            onClick={async () => {
              try {
                await navigator.clipboard.writeText(quickSelection.text);
                pushToast(lang === 'vi' ? 'Đã sao chép văn bản' : 'Copied text', 'cyan');
              } catch {
                pushToast(
                  lang === 'vi' ? 'Không thể truy cập bảng nhớ tạm' : 'Clipboard access denied',
                  'rose'
                );
              }
              setQuickSelection(null);
            }}
            className="glass-pill-btn px-2 py-1 rounded-xl text-[11px]"
          >
            <Copy className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* Inserted Image Objects (Selectable, Draggable, Resizable with Shift-aspect, Croppable, Rotatable) */}
      {pageImages.map((img) => {
        const isSelected = !readOnly && selectedImageId === img.id;
        const c = img.crop;
        const clipPath = c
          ? `inset(${c.top * 100}% ${c.right * 100}% ${c.bottom * 100}% ${c.left * 100}%)`
          : undefined;
        return (
          <div
            key={img.id}
            onClick={(e) => {
              if (readOnly) return;
              e.stopPropagation();
              selectImageItem(img.id);
              setRightDock(true, 'properties');
            }}
            style={{
              left: `${img.rect.x * 100}%`,
              top: `${img.rect.y * 100}%`,
              width: `${img.rect.width * 100}%`,
              height: `${img.rect.height * 100}%`,
            }}
            className={`group absolute border z-24 ${
              readOnly
                ? 'pointer-events-none border-transparent'
                : isSelected
                ? 'pointer-events-auto border-[var(--accent-primary)] ring-2 ring-[var(--border-accent)]'
                : 'pointer-events-auto border-transparent hover:border-[var(--accent-primary)]'
            }`}
          >
            <img
              src={img.dataUrl}
              alt="Inserted"
              draggable={false}
              onPointerDown={(e) => beginObjectDrag(e, 'image', img.id, img.rect, 'move')}
              style={{
                opacity: img.opacity,
                transform: `rotate(${img.rotation}deg)`,
                clipPath,
              }}
              className="w-full h-full object-contain cursor-move select-none"
            />
            {!readOnly && (
              <>
                <div className="opacity-0 group-hover:opacity-100 absolute -top-7 right-0 flex items-center gap-1 bg-[var(--surface-elevated)] border border-[var(--border-accent)] rounded-lg px-1.5 py-0.5 shadow-sm">
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      updateImageItem(img.id, { rotation: (img.rotation + 90) % 360 });
                    }}
                    className="text-[var(--accent-primary)] p-0.5"
                    title="Rotate 90°"
                  >
                    <RotateCw className="w-3 h-3" />
                  </button>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      deleteImageItem(img.id);
                    }}
                    className="text-rose-400 p-0.5"
                    title="Delete"
                  >
                    <Trash2 className="w-3 h-3" />
                  </button>
                </div>
                <div
                  onPointerDown={(e) => beginObjectDrag(e, 'image', img.id, img.rect, 'resize')}
                  className="opacity-0 group-hover:opacity-100 absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 rounded-full bg-[var(--accent-primary)] border-2 border-[var(--bg-obsidian-void)] cursor-nwse-resize"
                />
              </>
            )}
          </div>
        );
      })}

      {/* Sticky Notes, Callouts & Stamps HTML Overlays */}
      {pageAnnotations
        .filter((a) => !a.isNativeImported && (a.kind === 'note' || a.kind === 'callout' || a.kind === 'stamp'))
        .map((ann) => {
          if (!ann.rect) return null;
          const isSelected = !readOnly && selectedAnnotationId === ann.id;

          if (ann.kind === 'stamp') {
            return (
              <div
                key={ann.id}
                style={{
                  left: `${ann.rect.x * 100}%`,
                  top: `${ann.rect.y * 100}%`,
                  width: `${ann.rect.width * 100}%`,
                  height: `${ann.rect.height * 100}%`,
                  borderColor: ann.stampImageDataUrl ? 'transparent' : ann.color,
                  color: ann.color,
                  opacity: ann.opacity,
                }}
                onClick={(e) => {
                  if (readOnly) return;
                  e.stopPropagation();
                  if (activeTool === 'eraser') deleteAnnotation(ann.id);
                  else {
                    selectAnnotation(ann.id);
                    setRightDock(true, 'properties');
                  }
                }}
                onPointerDown={(e) => {
                  if (!readOnly && activeTool !== 'eraser') {
                    beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'move');
                  }
                }}
                className={`group absolute border-2 rounded-lg flex items-center justify-center font-extrabold tracking-widest uppercase select-none z-22 ${
                  readOnly
                    ? 'pointer-events-none'
                    : `pointer-events-auto cursor-move ${isSelected ? 'ring-2 ring-[var(--accent-primary)]' : ''}`
                } ${ann.stampImageDataUrl ? '' : 'bg-white/10 backdrop-blur-[1px]'}`}
              >
                {ann.stampImageDataUrl ? (
                  <img
                    src={ann.stampImageDataUrl}
                    alt={ann.text || 'Stamp'}
                    draggable={false}
                    className="w-full h-full object-contain pointer-events-none"
                  />
                ) : (
                  <span style={{ fontSize: `${Math.max(10, 14 * tab.zoom)}px` }}>{ann.text}</span>
                )}
                {!readOnly && (
                  <>
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        deleteAnnotation(ann.id);
                      }}
                      className="opacity-0 group-hover:opacity-100 absolute -top-2.5 -right-2.5 w-5 h-5 rounded-full bg-rose-500 text-white flex items-center justify-center"
                    >
                      <X className="w-3 h-3" />
                    </button>
                    <div
                      onPointerDown={(e) =>
                        beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'resize')
                      }
                      className="opacity-0 group-hover:opacity-100 absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 rounded-full bg-[var(--accent-primary)] border-2 border-[var(--bg-obsidian-void)] cursor-nwse-resize"
                    />
                  </>
                )}
              </div>
            );
          }

          const isExpanded = expandedNoteIds.has(ann.id);
          const draftText = replyDrafts[ann.id] || '';
          return (
            <div
              key={ann.id}
              style={{
                left: `${ann.rect.x * 100}%`,
                top: `${ann.rect.y * 100}%`,
              }}
              className={`absolute z-26 ${readOnly ? 'pointer-events-none' : 'pointer-events-auto'}`}
            >
              <button
                onPointerDown={(e) => {
                  if (!readOnly && e.shiftKey) {
                    beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'move');
                  }
                }}
                onClick={(e) => {
                  if (readOnly) return;
                  e.stopPropagation();
                  if (activeTool === 'eraser') {
                    deleteAnnotation(ann.id);
                  } else {
                    toggleNoteExpanded(ann.id);
                    selectAnnotation(ann.id);
                  }
                }}
                title={ann.text || (ann.kind === 'callout' ? 'Callout' : 'Note')}
                className={`w-7 h-7 rounded-xl flex items-center justify-center hover:scale-105 shadow-md ${
                  ann.kind === 'callout'
                    ? 'bg-[var(--accent-secondary)] text-white'
                    : 'bg-[var(--accent-primary)] text-[var(--accent-on-primary)]'
                }`}
              >
                <MessageSquare className="w-4 h-4" />
              </button>

              {isExpanded && !readOnly && (
                <div
                  onPointerDown={(e) => e.stopPropagation()}
                  className={`glass-modal absolute w-64 rounded-2xl p-3 text-xs space-y-2 animate-glass-in z-35 ${
                    ann.rect.x > 0.65 ? 'right-0' : 'left-0'
                  } ${ann.rect.y > 0.72 ? 'bottom-full mb-1.5' : 'top-full mt-1.5'}`}
                >
                  <div className="flex items-center justify-between gap-2">
                    <div
                      onPointerDown={(e) =>
                        beginObjectDrag(e, 'annotation', ann.id, ann.rect!, 'move')
                      }
                      className="flex items-center gap-1 font-semibold text-[var(--accent-primary)] cursor-move"
                    >
                      <GripVertical className="w-3 h-3" />
                      <span>{ann.author}</span>
                    </div>
                    <div className="flex items-center gap-1">
                      <button
                        onClick={() => deleteAnnotation(ann.id)}
                        className="text-rose-400 hover:bg-rose-500/20 p-1 rounded"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                      <button
                        onClick={() => toggleNoteExpanded(ann.id)}
                        className="text-[#94A3B8] hover:text-white p-1"
                      >
                        <X className="w-3 h-3" />
                      </button>
                    </div>
                  </div>
                  <textarea
                    value={ann.text || ''}
                    onFocus={() => pushUndoCheckpoint()}
                    onChange={(e) => updateAnnotation(ann.id, { text: e.target.value }, false)}
                    rows={3}
                    className="glass-well w-full rounded-xl p-2 text-xs text-[#E2E8F0] focus:outline-none"
                  />
                  {(ann.replies || []).map((rep) => (
                    <div
                      key={rep.id}
                      className="pl-2 border-l-2 border-[var(--border-accent)] text-[11px] text-[var(--chrome-secondary)]"
                    >
                      <span className="text-[var(--accent-primary)] font-medium">{rep.author}: </span>
                      {rep.content}
                    </div>
                  ))}
                  <div className="flex items-center gap-1">
                    <input
                      value={draftText}
                      onChange={(e) =>
                        setReplyDrafts((prev) => ({ ...prev, [ann.id]: e.target.value }))
                      }
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' && !e.shiftKey) {
                          e.preventDefault();
                          if (!draftText.trim()) return;
                          updateAnnotation(ann.id, {
                            replies: [
                              ...(ann.replies || []),
                              {
                                id: crypto.randomUUID(),
                                author: authorName,
                                content: draftText.trim(),
                                createdAt: new Date().toISOString(),
                              },
                            ],
                          });
                          setReplyDrafts((prev) => ({ ...prev, [ann.id]: '' }));
                        }
                      }}
                      placeholder={lang === 'vi' ? 'Trả lời... (Enter)' : 'Reply... (Enter)'}
                      className="glass-well flex-1 rounded-lg px-2 py-1 text-[11px] text-[#E2E8F0] focus:outline-none"
                    />
                    <button
                      onClick={() => {
                        if (!draftText.trim()) return;
                        updateAnnotation(ann.id, {
                          replies: [
                            ...(ann.replies || []),
                            {
                              id: crypto.randomUUID(),
                              author: authorName,
                              content: draftText.trim(),
                              createdAt: new Date().toISOString(),
                            },
                          ],
                        });
                        setReplyDrafts((prev) => ({ ...prev, [ann.id]: '' }));
                      }}
                      className="glass-cta-btn w-6 h-6 rounded-lg"
                    >
                      <Send className="w-3 h-3" />
                    </button>
                  </div>
                </div>
              )}
            </div>
          );
        })}

      {/* Custom Placed AcroForm Fields (Draggable, Resizable & Editable Properties) */}
      {pageFormFields.map((cf) => {
        const isSelected = !readOnly && selectedFormFieldId === cf.id;
        return (
          <div
            key={cf.id}
            onClick={(e) => {
              if (readOnly) return;
              e.stopPropagation();
              selectFormField(cf.id);
              setRightDock(true, 'properties');
            }}
            style={{
              left: `${cf.rect.x * 100}%`,
              top: `${cf.rect.y * 100}%`,
              width: `${cf.rect.width * 100}%`,
              height: `${cf.rect.height * 100}%`,
            }}
            className={`group absolute border bg-amber-50/90 rounded-[4px] flex items-center px-1.5 z-24 ${
              readOnly
                ? 'pointer-events-none border-[var(--border-accent)]'
                : isSelected
                ? 'pointer-events-auto border-[var(--accent-primary)] ring-2 ring-[var(--border-accent)]'
                : 'pointer-events-auto border-[var(--accent-primary)]'
            }`}
          >
            {!readOnly && (
              <div
                onPointerDown={(e) => beginObjectDrag(e, 'form', cf.id, cf.rect, 'move')}
                title="Drag to move field"
                className="opacity-0 group-hover:opacity-100 absolute -top-5 left-0 flex items-center gap-0.5 bg-[var(--surface-elevated)] text-[var(--accent-primary)] border border-[var(--border-accent)] rounded px-1 py-0.5 text-[9px] font-mono cursor-move shadow-sm"
              >
                <GripVertical className="w-2.5 h-2.5" />
                <span>{cf.name}</span>
              </div>
            )}

            {cf.type === 'checkbox' ? (
              <input
                type="checkbox"
                disabled={readOnly}
                checked={Boolean(cf.value)}
                onChange={(e) => updateFormField(cf.id, { value: e.target.checked })}
                className="w-4 h-4 mx-auto accent-[var(--accent-primary)]"
              />
            ) : cf.type === 'dropdown' ? (
              <select
                disabled={readOnly}
                value={String(cf.value || '')}
                onChange={(e) => updateFormField(cf.id, { value: e.target.value })}
                className="w-full h-full bg-transparent text-slate-900 text-xs focus:outline-none"
              >
                {(cf.options || []).map((o) => (
                  <option key={o} value={o}>
                    {o}
                  </option>
                ))}
              </select>
            ) : cf.multiline ? (
              <textarea
                readOnly={readOnly}
                value={String(cf.value || '')}
                placeholder={cf.name}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => updateFormField(cf.id, { value: e.target.value }, false)}
                className="w-full h-full bg-transparent text-slate-900 text-xs resize-none focus:outline-none"
              />
            ) : (
              <input
                type="text"
                readOnly={readOnly}
                value={String(cf.value || '')}
                placeholder={cf.type === 'signature' ? 'Signature Field' : cf.name}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => updateFormField(cf.id, { value: e.target.value }, false)}
                className="w-full h-full bg-transparent text-slate-900 text-xs focus:outline-none"
              />
            )}

            {!readOnly && (
              <>
                <button
                  onClick={(e) => {
                    e.stopPropagation();
                    deleteFormField(cf.id);
                  }}
                  className="opacity-0 group-hover:opacity-100 absolute -top-2.5 -right-2.5 w-4 h-4 rounded-full bg-rose-500 text-white flex items-center justify-center"
                >
                  <X className="w-2.5 h-2.5" />
                </button>
                <div
                  onPointerDown={(e) => beginObjectDrag(e, 'form', cf.id, cf.rect, 'resize')}
                  className="opacity-0 group-hover:opacity-100 absolute -bottom-1.5 -right-1.5 w-3 h-3 rounded-full bg-[var(--accent-primary)] border-2 border-[var(--bg-obsidian-void)] cursor-nwse-resize"
                />
              </>
            )}
          </div>
        );
      })}

      {/* Placed e-Signatures (Now Fully Draggable, Resizable & Selectable!) */}
      {pageSignatures.map((sig) => {
        const isSelected = !readOnly && selectedSignatureId === sig.id;
        return (
          <div
            key={sig.id}
            onClick={(e) => {
              if (readOnly) return;
              e.stopPropagation();
              selectSignature(sig.id);
              setRightDock(true, 'properties');
            }}
            onPointerDown={(e) => beginObjectDrag(e, 'signature', sig.id, sig.rect, 'move')}
            style={{
              left: `${sig.rect.x * 100}%`,
              top: `${sig.rect.y * 100}%`,
              width: `${sig.rect.width * 100}%`,
              height: `${sig.rect.height * 100}%`,
            }}
            className={`group absolute border border-dashed rounded-lg flex flex-col justify-between p-1 z-25 ${
              readOnly
                ? 'pointer-events-none border-transparent'
                : isSelected
                ? 'pointer-events-auto border-[var(--accent-primary)] ring-2 ring-[var(--border-accent)] cursor-move'
                : 'pointer-events-auto border-[var(--border-accent)] hover:border-[var(--accent-primary)] cursor-move'
            }`}
          >
            <img
              src={sig.dataUrl}
              alt={sig.signerName}
              draggable={false}
              className="w-full flex-1 object-contain min-h-0 pointer-events-none"
            />
            {sig.showMetadataBadge && (
              <div className="text-[9px] text-slate-700 font-mono truncate border-t border-slate-400/40 pt-0.5 pointer-events-none">
                {sig.signerName} • {sig.timestamp}
              </div>
            )}
            {!readOnly && (
              <>
                <button
                  onClick={(e) => {
                    e.stopPropagation();
                    deletePlacedSignature(sig.id);
                  }}
                  className="opacity-0 group-hover:opacity-100 absolute -top-2.5 -right-2.5 w-5 h-5 rounded-full bg-rose-500 text-white flex items-center justify-center"
                >
                  <X className="w-3 h-3" />
                </button>
                <div
                  onPointerDown={(e) => beginObjectDrag(e, 'signature', sig.id, sig.rect, 'resize')}
                  className="opacity-0 group-hover:opacity-100 absolute -bottom-1.5 -right-1.5 w-3.5 h-3.5 rounded-full bg-[var(--accent-primary)] border-2 border-[var(--bg-obsidian-void)] cursor-nwse-resize"
                />
              </>
            )}
          </div>
        );
      })}

      {/* Redaction Preview Marks */}
      {pageRedactions.map((mark) => (
        <div
          key={mark.id}
          style={{
            left: `${mark.rect.x * 100}%`,
            top: `${mark.rect.y * 100}%`,
            width: `${mark.rect.width * 100}%`,
            height: `${mark.rect.height * 100}%`,
          }}
          className={`group absolute bg-[#141210]/88 border-2 border-rose-500 flex items-center justify-center z-26 ${
            readOnly ? 'pointer-events-none' : 'pointer-events-auto'
          }`}
        >
          <span className="text-[10px] font-mono font-bold text-rose-300 truncate px-1">
            {mark.overlayText}
          </span>
          {!readOnly && (
            <button
              onClick={() => deleteRedactionMark(mark.id)}
              className="opacity-0 group-hover:opacity-100 absolute -top-2.5 -right-2.5 w-5 h-5 rounded-full bg-rose-500 text-white flex items-center justify-center"
            >
              <X className="w-3 h-3" />
            </button>
          )}
        </div>
      ))}

      {/* Interactive Crop Tool Controls with Direct 4-Edge Drag Handles + Apply to All Pages */}
      {!readOnly && activeTool === 'crop' && logicalPageNumber === tab.currentPage && (
        <div className="absolute inset-0 pointer-events-auto z-30">
          <div
            style={{
              top: `${draftCrop.top * 100}%`,
              right: `${draftCrop.right * 100}%`,
              bottom: `${draftCrop.bottom * 100}%`,
              left: `${draftCrop.left * 100}%`,
            }}
            className="absolute border-2 border-[var(--accent-primary)] shadow-[0_0_0_9999px_rgba(20,18,16,0.62)]"
          >
            {/* Direct draggable edge handles */}
            <div
              onPointerDown={(e) => {
                e.stopPropagation();
                cropDragRef.current = { edge: 'top', startClientX: e.clientX, startClientY: e.clientY, orig: { ...draftCrop } };
              }}
              className="absolute -top-1.5 inset-x-4 h-3 cursor-ns-resize flex items-center justify-center"
            >
              <span className="w-10 h-1.5 rounded-full bg-[var(--accent-primary)]" />
            </div>
            <div
              onPointerDown={(e) => {
                e.stopPropagation();
                cropDragRef.current = { edge: 'bottom', startClientX: e.clientX, startClientY: e.clientY, orig: { ...draftCrop } };
              }}
              className="absolute -bottom-1.5 inset-x-4 h-3 cursor-ns-resize flex items-center justify-center"
            >
              <span className="w-10 h-1.5 rounded-full bg-[var(--accent-primary)]" />
            </div>
            <div
              onPointerDown={(e) => {
                e.stopPropagation();
                cropDragRef.current = { edge: 'left', startClientX: e.clientX, startClientY: e.clientY, orig: { ...draftCrop } };
              }}
              className="absolute -left-1.5 inset-y-4 w-3 cursor-ew-resize flex items-center justify-center"
            >
              <span className="h-10 w-1.5 rounded-full bg-[var(--accent-primary)]" />
            </div>
            <div
              onPointerDown={(e) => {
                e.stopPropagation();
                cropDragRef.current = { edge: 'right', startClientX: e.clientX, startClientY: e.clientY, orig: { ...draftCrop } };
              }}
              className="absolute -right-1.5 inset-y-4 w-3 cursor-ew-resize flex items-center justify-center"
            >
              <span className="h-10 w-1.5 rounded-full bg-[var(--accent-primary)]" />
            </div>

            <div className="glass-modal absolute top-3 left-1/2 -translate-x-1/2 rounded-2xl px-3 py-2 flex flex-wrap items-center justify-center gap-2 text-xs whitespace-nowrap max-w-[92%]">
              <button
                onClick={() => setPageCrop(logicalPageNumber, draftCrop)}
                className="glass-cta-btn px-2.5 py-1 rounded-xl text-[11px]"
              >
                <Check className="w-3 h-3" />
                <span>{lang === 'vi' ? 'Áp dụng trang này' : 'Apply Page'}</span>
              </button>
              <button
                onClick={() => {
                  applyCropToPages(
                    {
                      top: draftCrop.top,
                      right: draftCrop.right,
                      bottom: draftCrop.bottom,
                      left: draftCrop.left,
                    },
                    'all'
                  );
                  pushToast(
                    lang === 'vi' ? 'Đã cắt lề cho tất cả các trang' : 'Applied crop to all pages',
                    'emerald'
                  );
                }}
                className="glass-pill-btn px-2.5 py-1 rounded-xl text-[11px] text-[var(--accent-primary)]"
              >
                {lang === 'vi' ? 'Tất cả trang' : 'All Pages'}
              </button>
              <button
                onClick={() => {
                  applyCropToPages(
                    {
                      top: draftCrop.top,
                      right: draftCrop.right,
                      bottom: draftCrop.bottom,
                      left: draftCrop.left,
                    },
                    'odd'
                  );
                  pushToast(
                    lang === 'vi' ? 'Đã cắt lề cho các trang lẻ' : 'Applied crop to odd pages',
                    'emerald'
                  );
                }}
                className="glass-pill-btn px-2 py-1 rounded-xl text-[11px]"
              >
                {lang === 'vi' ? 'Trang lẻ' : 'Odd'}
              </button>
              <button
                onClick={() => {
                  applyCropToPages(
                    {
                      top: draftCrop.top,
                      right: draftCrop.right,
                      bottom: draftCrop.bottom,
                      left: draftCrop.left,
                    },
                    'even'
                  );
                  pushToast(
                    lang === 'vi' ? 'Đã cắt lề cho các trang chẵn' : 'Applied crop to even pages',
                    'emerald'
                  );
                }}
                className="glass-pill-btn px-2 py-1 rounded-xl text-[11px]"
              >
                {lang === 'vi' ? 'Trang chẵn' : 'Even'}
              </button>
              <button
                onClick={() => {
                  setPageCrop(logicalPageNumber, null);
                  setDraftCrop({
                    pageNumber: logicalPageNumber,
                    top: 0.05,
                    right: 0.05,
                    bottom: 0.05,
                    left: 0.05,
                  });
                }}
                className="glass-pill-btn px-2 py-1 rounded-xl text-[11px]"
              >
                {lang === 'vi' ? 'Đặt lại' : 'Reset'}
              </button>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
