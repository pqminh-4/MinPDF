import React, { useState } from 'react';
import {
  BookOpen,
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
  const { t } = useTranslation();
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
      <div className="glass-island rounded-full px-3 py-1.5 flex items-center gap-1.5 pointer-events-auto">
        {/* Page Navigation */}
        <button
          onClick={() => onJumpToPage(Math.max(1, activeTab.currentPage - 1))}
          disabled={activeTab.currentPage <= 1}
          className="glass-pill-btn w-7 h-7 rounded-full"
        >
          <ChevronLeft className="w-4 h-4" />
        </button>

        <div className="flex items-center gap-1 text-xs font-mono px-1">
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
            className="w-10 text-center rounded-lg bg-[#05070D]/80 border border-white/10 focus:border-[#22D3EE] focus:outline-none py-0.5 text-[#E2E8F0]"
          />
          <span className="text-[#94A3B8]">
            {t.app.of} {totalPages}
          </span>
        </div>

        <button
          onClick={() => onJumpToPage(Math.min(totalPages, activeTab.currentPage + 1))}
          disabled={activeTab.currentPage >= totalPages}
          className="glass-pill-btn w-7 h-7 rounded-full"
        >
          <ChevronRight className="w-4 h-4" />
        </button>

        <div className="w-px h-5 bg-white/10 mx-1" />

        {/* Zoom + Fit Width / Fit Page Controls */}
        <button
          onClick={() => setZoom(activeTab.id, activeTab.zoom - 0.15)}
          className="glass-pill-btn w-7 h-7 rounded-full"
          title="Zoom Out (Ctrl+-)"
        >
          <ZoomOut className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={() => setZoom(activeTab.id, 1.0)}
          className="text-xs font-mono text-[#E2E8F0] hover:text-[#22D3EE] px-1.5 min-w-[46px] text-center transition"
          title="100% (Ctrl+0)"
        >
          {Math.round(activeTab.zoom * 100)}%
        </button>

        <button
          onClick={() => setZoom(activeTab.id, activeTab.zoom + 0.15)}
          className="glass-pill-btn w-7 h-7 rounded-full"
          title="Zoom In (Ctrl++)"
        >
          <ZoomIn className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={() => triggerFit('width')}
          className="glass-pill-btn w-7 h-7 rounded-full"
          title={t.view.fitWidth}
        >
          <MoveHorizontal className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={() => triggerFit('page')}
          className="glass-pill-btn w-7 h-7 rounded-full"
          title={t.view.fitPage}
        >
          <Maximize2 className="w-3 h-3" />
        </button>

        <div className="w-px h-5 bg-white/10 mx-1" />

        {/* View Layout Switcher */}
        <div className="flex items-center gap-1">
          {layouts.map((l) => (
            <button
              key={l.id}
              data-active={viewLayout === l.id}
              onClick={() => setViewLayout(l.id)}
              title={l.label}
              className="glass-pill-btn w-7 h-7 rounded-full"
            >
              {l.icon}
            </button>
          ))}
        </div>

        <div className="w-px h-5 bg-white/10 mx-1" />

        {/* Temporary Viewer Rotation (does NOT dirty PDF; permanent page rotation lives in Thumbnails / Page Organizer) */}
        <button
          onClick={() => rotateView(activeTab.id, -90)}
          title={t.view.rotateLeft}
          className="glass-pill-btn w-7 h-7 rounded-full"
        >
          <RotateCcw className="w-3.5 h-3.5" />
        </button>
        <button
          onClick={() => rotateView(activeTab.id, 90)}
          title={t.view.rotateRight}
          className="glass-pill-btn w-7 h-7 rounded-full"
        >
          <RotateCw className="w-3.5 h-3.5" />
        </button>

        {/* Smart Obsidian Dark Page Filter Picker */}
        <div className="relative">
          <button
            data-active={paperTheme !== 'original'}
            onClick={() => setThemeMenuOpen((v) => !v)}
            title={t.view.paperTheme}
            className="glass-pill-btn h-7 px-2.5 rounded-full text-xs"
          >
            {paperTheme === 'original' ? (
              <Sun className="w-3.5 h-3.5 text-amber-300" />
            ) : (
              <Moon className="w-3.5 h-3.5 text-[#22D3EE]" />
            )}
            <span className="hidden md:inline">
              {paperTheme === 'obsidian'
                ? 'Obsidian'
                : paperTheme === 'original'
                ? 'Light'
                : paperTheme}
            </span>
          </button>

          {themeMenuOpen && (
            <div className="glass-modal absolute bottom-10 right-0 w-52 rounded-2xl p-1.5 flex flex-col gap-1 animate-glass-in">
              {paperThemes.map((pt) => (
                <button
                  key={pt.id}
                  onClick={() => {
                    setPaperTheme(pt.id);
                    setThemeMenuOpen(false);
                  }}
                  className={`flex items-center gap-2.5 px-2.5 py-2 rounded-xl text-xs transition ${
                    paperTheme === pt.id
                      ? 'bg-[#22D3EE]/18 text-[#E2E8F0] border border-[#22D3EE]/40'
                      : 'text-[#94A3B8] hover:bg-white/5 hover:text-[#E2E8F0]'
                  }`}
                >
                  <span
                    className="w-3.5 h-3.5 rounded-full border border-white/25 shrink-0"
                    style={{ backgroundColor: pt.dot }}
                  />
                  <span>{pt.label}</span>
                </button>
              ))}
            </div>
          )}
        </div>

        {/* Presentation Fullscreen Toggle */}
        <button
          data-active={presentationMode}
          onClick={() => setPresentationMode(!presentationMode)}
          title={`${t.app.presentation} (F5)`}
          className="glass-pill-btn w-7 h-7 rounded-full"
        >
          <Maximize className="w-3.5 h-3.5" />
        </button>
      </div>
    </div>
  );
};
