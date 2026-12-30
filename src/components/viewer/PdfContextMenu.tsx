import React, { useEffect, useRef } from 'react';
import {
  Copy,
  EyeOff,
  Highlighter,
  Printer,
  RotateCcw,
  RotateCw,
  Search,
  StickyNote,
  Type,
  Underline,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { printActiveDocument } from '@/services/pdf/documentActions';
import type { NormalizedRect, OpenDocumentTab } from '@/types/pdf';

export interface PdfContextMenuState {
  x: number;
  y: number;
  pageNumber: number;
  selectedText: string;
  selectionRects: NormalizedRect[];
  normPoint: { x: number; y: number };
}

interface PdfContextMenuProps {
  menu: PdfContextMenuState | null;
  tab: OpenDocumentTab;
  onClose: () => void;
}

export const PdfContextMenu: React.FC<PdfContextMenuProps> = ({ menu, tab, onClose }) => {
  const { lang } = useTranslation();
  const menuRef = useRef<HTMLDivElement>(null);

  const authorName = useWorkspaceStore((s) => s.authorName);
  const toolStyle = useWorkspaceStore((s) => s.toolStyle);
  const addAnnotation = useWorkspaceStore((s) => s.addAnnotation);
  const addRedactionMarksBatch = useWorkspaceStore((s) => s.addRedactionMarksBatch);
  const addTextEdit = useWorkspaceStore((s) => s.addTextEdit);
  const setMode = useWorkspaceStore((s) => s.setMode);
  const setActiveTool = useWorkspaceStore((s) => s.setActiveTool);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const setSearchOptions = useWorkspaceStore((s) => s.setSearchOptions);
  const setZoom = useWorkspaceStore((s) => s.setZoom);
  const rotateView = useWorkspaceStore((s) => s.rotateView);
  const pushToast = useWorkspaceStore((s) => s.pushToast);

  useEffect(() => {
    if (!menu) return;
    const onPointerDown = (e: MouseEvent) => {
      if (menuRef.current && !menuRef.current.contains(e.target as Node)) {
        onClose();
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener('mousedown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('mousedown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [menu, onClose]);

  if (!menu) return null;

  const menuW = 228;
  const menuH = menu.selectedText ? 360 : 230;
  const left = Math.max(8, Math.min(window.innerWidth - menuW - 8, menu.x));
  const top = Math.max(8, Math.min(window.innerHeight - menuH - 8, menu.y));

  const clearDomSelection = () => {
    try {
      window.getSelection()?.removeAllRanges();
    } catch {
      // ignore
    }
  };

  const handleCopy = async () => {
    try {
      await navigator.clipboard.writeText(menu.selectedText);
      pushToast(lang === 'vi' ? 'Đã sao chép văn bản' : 'Copied selected text', 'emerald');
    } catch {
      pushToast(lang === 'vi' ? 'Không thể truy cập bảng nhớ tạm' : 'Clipboard access denied', 'rose');
    }
    onClose();
  };

  const handleMarkupSelection = (kind: 'highlight' | 'underline') => {
    if (menu.selectionRects.length === 0) return;
    addAnnotation({
      id: crypto.randomUUID(),
      pageNumber: menu.pageNumber,
      kind,
      color: kind === 'highlight' ? '#F59E0B' : '#D4933E',
      opacity: kind === 'highlight' ? 0.38 : 0.9,
      strokeWidth: 2,
      rects: menu.selectionRects,
      text: menu.selectedText,
      author: authorName,
      createdAt: new Date().toISOString(),
      replies: [],
    });
    clearDomSelection();
    onClose();
  };

  const handleRedactSelection = () => {
    if (menu.selectionRects.length === 0) return;
    addRedactionMarksBatch(
      menu.selectionRects.map((rect) => ({
        id: crypto.randomUUID(),
        pageNumber: menu.pageNumber,
        rect,
        overlayText: toolStyle.redactionOverlayText || '[MẬT]',
        fillColor: toolStyle.redactionFillColor || '#141210',
        textColor: '#E2E8F0',
        matchedText: menu.selectedText,
      }))
    );
    setRightDock(true, 'security');
    clearDomSelection();
    pushToast(
      lang === 'vi' ? 'Đã đánh dấu vùng ẩn thông tin (Redaction)' : 'Marked selection for redaction',
      'amber'
    );
    onClose();
  };

  const handleSearchSelection = () => {
    setSearchOptions({ query: menu.selectedText });
    setRightDock(true, 'search');
    window.setTimeout(() => {
      window.dispatchEvent(new CustomEvent('minpdf-focus-search'));
    }, 40);
    onClose();
  };

  const handleAddTextHere = () => {
    setMode('edit');
    setActiveTool('addText');
    addTextEdit({
      id: crypto.randomUUID(),
      pageNumber: menu.pageNumber,
      isReplacement: false,
      rect: {
        x: Math.max(0.04, Math.min(0.72, menu.normPoint.x)),
        y: Math.max(0.04, Math.min(0.88, menu.normPoint.y)),
        width: 0.24,
        height: 0.055,
      },
      text: lang === 'vi' ? 'Nhập văn bản...' : 'Enter text...',
      fontFamily: toolStyle.fontFamily,
      fontSize: toolStyle.fontSize,
      bold: toolStyle.bold,
      italic: toolStyle.italic,
      underline: toolStyle.underline,
      strikethrough: toolStyle.strikethrough,
      color: toolStyle.textColor,
      backgroundColor: toolStyle.textBackgroundColor,
      borderColor: toolStyle.textBorderColor,
      borderWidth: toolStyle.textBorderWidth,
      padding: toolStyle.textPadding,
      align: toolStyle.align,
      lineHeight: toolStyle.lineHeight,
      letterSpacing: toolStyle.letterSpacing,
      textTransform: toolStyle.textTransform,
      rotation: 0,
      opacity: 1,
    });
    onClose();
  };

  const handleAddNoteHere = () => {
    setMode('annotate');
    addAnnotation({
      id: crypto.randomUUID(),
      pageNumber: menu.pageNumber,
      kind: 'note',
      color: '#F59E0B',
      opacity: 1,
      strokeWidth: 2,
      rect: {
        x: Math.max(0.03, Math.min(0.92, menu.normPoint.x)),
        y: Math.max(0.03, Math.min(0.92, menu.normPoint.y)),
        width: 0.04,
        height: 0.04,
      },
      text: '',
      author: authorName,
      createdAt: new Date().toISOString(),
      replies: [],
    });
    onClose();
  };

  const itemCls =
    'w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left transition';

  return (
    <div
      ref={menuRef}
      role="menu"
      style={{ left, top, width: menuW }}
      className="fixed z-60 glass-modal rounded-2xl p-1.5 flex flex-col gap-0.5 shadow-2xl animate-glass-in"
    >
      {menu.selectedText && (
        <>
          <button type="button" role="menuitem" onClick={handleCopy} className={itemCls}>
            <Copy className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
            <span>{lang === 'vi' ? 'Sao chép văn bản' : 'Copy selected text'}</span>
          </button>
          {menu.selectionRects.length > 0 && (
            <>
              <button
                type="button"
                role="menuitem"
                onClick={() => handleMarkupSelection('highlight')}
                className={itemCls}
              >
                <Highlighter className="w-3.5 h-3.5 text-amber-400" />
                <span>{lang === 'vi' ? 'Tô sáng vùng chọn' : 'Highlight selection'}</span>
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => handleMarkupSelection('underline')}
                className={itemCls}
              >
                <Underline className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                <span>{lang === 'vi' ? 'Gạch chân vùng chọn' : 'Underline selection'}</span>
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={handleRedactSelection}
                className={itemCls}
              >
                <EyeOff className="w-3.5 h-3.5 text-rose-400" />
                <span>{lang === 'vi' ? 'Đánh dấu ẩn thông tin' : 'Mark for Redaction'}</span>
              </button>
            </>
          )}
          <button type="button" role="menuitem" onClick={handleSearchSelection} className={itemCls}>
            <Search className="w-3.5 h-3.5 text-[var(--chrome-secondary)]" />
            <span>{lang === 'vi' ? 'Tìm trong tài liệu' : 'Search in document'}</span>
          </button>
          <div className="my-1 h-px bg-[var(--border-hairline)]" />
        </>
      )}

      <button type="button" role="menuitem" onClick={handleAddTextHere} className={itemCls}>
        <Type className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
        <span>{lang === 'vi' ? 'Thêm văn bản tại đây' : 'Add text here'}</span>
      </button>
      <button type="button" role="menuitem" onClick={handleAddNoteHere} className={itemCls}>
        <StickyNote className="w-3.5 h-3.5 text-amber-400" />
        <span>{lang === 'vi' ? 'Thêm ghi chú tại đây' : 'Add sticky note here'}</span>
      </button>

      <div className="my-1 h-px bg-[var(--border-hairline)]" />

      <button
        type="button"
        role="menuitem"
        onClick={() => {
          rotateView(tab.id, -90);
          onClose();
        }}
        className={itemCls}
      >
        <RotateCcw className="w-3.5 h-3.5 text-[var(--chrome-secondary)]" />
        <span>{lang === 'vi' ? 'Xoay chế độ xem trái' : 'Rotate view left'}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          rotateView(tab.id, 90);
          onClose();
        }}
        className={itemCls}
      >
        <RotateCw className="w-3.5 h-3.5 text-[var(--chrome-secondary)]" />
        <span>{lang === 'vi' ? 'Xoay chế độ xem phải' : 'Rotate view right'}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          setZoom(tab.id, tab.zoom + 0.15);
          onClose();
        }}
        className={itemCls}
      >
        <ZoomIn className="w-3.5 h-3.5 text-[var(--chrome-secondary)]" />
        <span>{lang === 'vi' ? 'Phóng to' : 'Zoom in'}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          setZoom(tab.id, tab.zoom - 0.15);
          onClose();
        }}
        className={itemCls}
      >
        <ZoomOut className="w-3.5 h-3.5 text-[var(--chrome-secondary)]" />
        <span>{lang === 'vi' ? 'Thu nhỏ' : 'Zoom out'}</span>
      </button>
      <button
        type="button"
        role="menuitem"
        onClick={() => {
          onClose();
          void printActiveDocument(tab);
        }}
        className={itemCls}
      >
        <Printer className="w-3.5 h-3.5 text-[var(--chrome-secondary)]" />
        <span>{lang === 'vi' ? 'In tài liệu' : 'Print document'}</span>
      </button>
    </div>
  );
};
