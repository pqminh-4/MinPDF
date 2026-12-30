import React, { useEffect, useRef, useState } from 'react';
import {
  BookOpen,
  Check,
  ChevronLeft,
  ChevronRight,
  File,
  Maximize,
  Maximize2,
  Moon,
  MoveHorizontal,
  RotateCcw,
  RotateCw,
  ScrollText,
  Sun,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import type { PaperTheme, ViewLayoutMode } from '@/types/pdf';

interface FloatingZoomHudProps {
  onJumpToPage: (page: number) => void;
}

export const FloatingZoomHud: React.FC<FloatingZoomHudProps> = ({ onJumpToPage }) => {
  const { t, lang } = useTranslation();
  const activeTab = useActiveTab();
  const paperTheme = useWorkspaceStore((s) => s.paperTheme);
  const viewLayout = useWorkspaceStore((s) => s.viewLayout);
  const presentationMode = useWorkspaceStore((s) => s.presentationMode);
  const setPaperTheme = useWorkspaceStore((s) => s.setPaperTheme);
  const setViewLayout = useWorkspaceStore((s) => s.setViewLayout);
  const setPresentationMode = useWorkspaceStore((s) => s.setPresentationMode);
  const setZoom = useWorkspaceStore((s) => s.setZoom);
  const rotateView = useWorkspaceStore((s) => s.rotateView);

  const [pageInput, setPageInput] = useState<string | null>(null);
  const [themeMenuOpen, setThemeMenuOpen] = useState(false);
  const themeMenuRef = useRef<HTMLDivElement>(null);

  // P2-06: Close paper theme popover on outside click or Escape
  useEffect(() => {
    if (!themeMenuOpen) return;
    const onPointerDown = (e: PointerEvent) => {
      if (themeMenuRef.current && !themeMenuRef.current.contains(e.target as Node)) {
        setThemeMenuOpen(false);
      }
    };
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === 'Escape') {
        e.stopPropagation();
        setThemeMenuOpen(false);
      }
    };
    window.addEventListener('pointerdown', onPointerDown, true);
    window.addEventListener('keydown', onKeyDown, true);
    return () => {
      window.removeEventListener('pointerdown', onPointerDown, true);
      window.removeEventListener('keydown', onKeyDown, true);
    };
  }, [themeMenuOpen]);

  if (!activeTab) return null;

  const totalPages = activeTab.edits.pages.filter((p) => !p.deleted).length || activeTab.pageCount;

  const handlePageCommit = () => {
    if (pageInput === null) return;
    const num = parseInt(pageInput, 10);
    if (!Number.isNaN(num)) {
      const clamped = Math.max(1, Math.min(totalPages, num));
      onJumpToPage(clamped);
    }
    setPageInput(null);
  };

  const triggerFit = (fit: 'width' | 'page') => {
    window.dispatchEvent(
      new CustomEvent('minpdf-fit-zoom', { detail: { tabId: activeTab.id, fit } })
    );
  };

  const paperThemes: Array<{ id: PaperTheme; label: string; dot: string }> = [
    { id: 'original', label: t.view.paperOriginal, dot: '#F8FAFC' },
    { id: 'obsidian', label: t.view.paperObsidian, dot: '#0B1120' },
    { id: 'sepia', label: t.view.paperSepia, dot: '#2A2218' },
    { id: 'slate', label: t.view.paperSlate, dot: '#1E293B' },
  ];

  const layouts: Array<{ id: ViewLayoutMode; label: string; icon: React.ReactNode }> = [
    { id: 'continuous', label: t.view.continuous, icon: <ScrollText className="w-3.5 h-3.5" /> },
    { id: 'single', label: t.view.single, icon: <File className="w-3.5 h-3.5" /> },
    { id: 'spread', label: t.view.spread, icon: <BookOpen className="w-3.5 h-3.5" /> },
  ];

  return (
    <div className="fixed bottom-4 left-1/2 -translate-x-1/2 z-40 pointer-events-none">
      <div className="glass-modal rounded-full h-9 px-2 flex items-center gap-0.5 pointer-events-auto">
        {/* Page Navigation */}
        <button
          onClick={() => onJumpToPage(Math.max(1, activeTab.currentPage - 1))}
          disabled={activeTab.currentPage <= 1}
          title={lang === 'vi' ? 'Trang trước ([ / PageUp)' : 'Previous Page ([ / PageUp)'}
          aria-label={lang === 'vi' ? 'Trang trước' : 'Previous Page'}
          className="glass-ghost-btn w-7 h-7 rounded-full"
        >
          <ChevronLeft className="w-3.5 h-3.5" />
        </button>

        <div className="flex items-center gap-1 text-[11.5px] font-mono tabular-nums px-1">
          <input
            type="text"
            value={pageInput !== null ? pageInput : String(activeTab.currentPage)}
            onFocus={() => setPageInput(String(activeTab.currentPage))}
            onChange={(e) => setPageInput(e.target.value)}
            onBlur={handlePageCommit}
            onKeyDown={(e) => {
              if (e.key === 'Enter') handlePageCommit();
              if (e.key === 'Escape') setPageInput(null);
            }}
            aria-label={t.app.page}
            className="obsidian-input w-9 h-6 text-center rounded-md text-[11.5px] font-mono tabular-nums"
          />
          <span className="text-[var(--chrome-muted)]">/ {totalPages}</span>
        </div>

        <button
          onClick={() => onJumpToPage(Math.min(totalPages, activeTab.currentPage + 1))}
          disabled={activeTab.currentPage >= totalPages}
          title={lang === 'vi' ? 'Trang sau (] / PageDown)' : 'Next Page (] / PageDown)'}
          aria-label={lang === 'vi' ? 'Trang sau' : 'Next Page'}
          className="glass-ghost-btn w-7 h-7 rounded-full"
        >
          <ChevronRight className="w-3.5 h-3.5" />
        </button>

        <div className="w-px h-3.5 bg-[var(--border-hairline)] mx-1" />

        {/* Zoom + Fit Controls */}
        <button
          onClick={() => setZoom(activeTab.id, activeTab.zoom - 0.15)}
          className="glass-ghost-btn w-7 h-7 rounded-full"
          title={lang === 'vi' ? 'Thu nhỏ (Ctrl+-)' : 'Zoom Out (Ctrl+-)'}
          aria-label={lang === 'vi' ? 'Thu nhỏ' : 'Zoom Out'}
        >
          <ZoomOut className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={() => setZoom(activeTab.id, 1.0)}
          className="text-[11.5px] font-mono tabular-nums text-[var(--chrome-platinum)] hover:text-[var(--accent-primary)] px-1 min-w-[44px] text-center"
          title="100% (Ctrl+0)"
        >
          {Math.round(activeTab.zoom * 100)}%
        </button>

        <button
          onClick={() => setZoom(activeTab.id, activeTab.zoom + 0.15)}
          className="glass-ghost-btn w-7 h-7 rounded-full"
          title={lang === 'vi' ? 'Phóng to (Ctrl++)' : 'Zoom In (Ctrl++)'}
          aria-label={lang === 'vi' ? 'Phóng to' : 'Zoom In'}
        >
          <ZoomIn className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={() => triggerFit('width')}
          className="glass-ghost-btn w-7 h-7 rounded-full"
          title={`${t.view.fitWidth} (Ctrl+Shift+1)`}
        >
          <MoveHorizontal className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={() => triggerFit('page')}
          className="glass-ghost-btn w-7 h-7 rounded-full"
          title={`${t.view.fitPage} (Ctrl+Shift+2)`}
        >
          <Maximize2 className="w-3 h-3" />
        </button>

        <div className="w-px h-3.5 bg-white/[0.09] mx-1" />

        {/* View Layout Switcher */}
        <div className="flex items-center gap-0.5">
          {layouts.map((l) => (
            <button
              key={l.id}
              data-active={viewLayout === l.id}
              onClick={() => setViewLayout(l.id)}
              title={l.label}
              className="glass-ghost-btn w-7 h-7 rounded-full"
            >
              <span className={viewLayout === l.id ? 'text-[var(--accent-primary-soft)]' : 'text-current'}>
                {l.icon}
              </span>
            </button>
          ))}
        </div>

        <div className="w-px h-3.5 bg-white/[0.09] mx-1" />

        {/* Temporary Viewer Rotation */}
        <button
          onClick={() => rotateView(activeTab.id, -90)}
          title={`${t.view.rotateLeft} (Ctrl+Shift+L)`}
          className="glass-ghost-btn w-7 h-7 rounded-full"
        >
          <RotateCcw className="w-3.5 h-3.5" />
        </button>
        <button
          onClick={() => rotateView(activeTab.id, 90)}
          title={`${t.view.rotateRight} (Ctrl+Shift+R)`}
          className="glass-ghost-btn w-7 h-7 rounded-full"
        >
          <RotateCw className="w-3.5 h-3.5" />
        </button>

        <div className="w-px h-3.5 bg-white/[0.09] mx-1" />

        {/* Smart Obsidian Dark Page Filter Picker */}
        <div ref={themeMenuRef} className="relative">
          <button
            data-active={paperTheme !== 'original'}
            onClick={() => setThemeMenuOpen((v) => !v)}
            title={`${t.view.paperTheme} (Ctrl+Shift+D)`}
            className="glass-ghost-btn h-7 px-2.5 rounded-full text-[11.5px] font-medium"
          >
            {paperTheme === 'original' ? (
              <Sun className="w-3.5 h-3.5" />
            ) : (
              <Moon className="w-3.5 h-3.5 text-[var(--accent-primary-soft)]" />
            )}
            <span className="hidden md:inline">
              {paperTheme === 'obsidian'
                ? 'Obsidian'
                : paperTheme === 'original'
                ? lang === 'vi'
                  ? 'Sáng'
                  : 'Light'
                : paperTheme === 'sepia'
                ? 'Sepia'
                : 'Slate'}
            </span>
          </button>

          {themeMenuOpen && (
            <div className="glass-modal absolute bottom-11 right-0 w-52 rounded-2xl p-1.5 flex flex-col gap-0.5 animate-glass-in">
              {paperThemes.map((pt) => {
                const selected = paperTheme === pt.id;
                return (
                  <button
                    key={pt.id}
                    onClick={() => {
                      setPaperTheme(pt.id);
                      setThemeMenuOpen(false);
                    }}
                    className={`flex items-center justify-between gap-2 px-2.5 py-2 rounded-xl text-xs ${
                      selected
                        ? 'bg-[var(--accent-primary-bg)] text-[var(--chrome-platinum)] border border-[var(--border-accent)]'
                        : 'text-[var(--chrome-secondary)] border border-transparent hover:bg-[var(--surface-hover)] hover:text-[var(--chrome-platinum)]'
                    }`}
                  >
                    <span className="flex items-center gap-2.5">
                      <span
                        className="w-3.5 h-3.5 rounded-full border border-[var(--border-strong)] shrink-0"
                        style={{ backgroundColor: pt.dot }}
                      />
                      <span>{pt.label}</span>
                    </span>
                    {selected && <Check className="w-3.5 h-3.5 text-[var(--accent-primary)] shrink-0" />}
                  </button>
                );
              })}
            </div>
          )}
        </div>

        {/* Presentation Fullscreen Toggle */}
        <button
          data-active={presentationMode}
          onClick={() => setPresentationMode(!presentationMode)}
          title={`${t.app.presentation} (F5)`}
          className="glass-ghost-btn w-7 h-7 rounded-full"
        >
          <Maximize className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
};
