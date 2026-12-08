import React, { useState } from 'react';
import {
  Columns2,
  Command,
  Download,
  FileText,
  FolderOpen,
  Languages,
  Maximize2,
  Minus,
  Plus,
  Printer,
  Redo2,
  Save,
  Undo2,
  X,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  openPdfSourceAsTab,
  printActiveDocument,
  saveActiveTab,
} from '@/services/pdf/documentActions';
import { MinPdfLogo } from '@/components/brand/MinPdfLogo';

interface ObsidianTitlebarProps {
  onPasswordPrompt: (source: {
    name: string;
    bytes: Uint8Array;
    filePath?: string;
    fileHandle?: FileSystemFileHandle;
  }) => void;
}

export const ObsidianTitlebar: React.FC<ObsidianTitlebarProps> = ({ onPasswordPrompt }) => {
  const { t, lang, setLanguage } = useTranslation();
  const bridge = getPlatformBridge();

  const tabs = useWorkspaceStore((s) => s.tabs);
  const activeTabId = useWorkspaceStore((s) => s.activeTabId);
  const splitView = useWorkspaceStore((s) => s.splitView);
  const isSaving = useWorkspaceStore((s) => s.isSaving);
  const setActiveTab = useWorkspaceStore((s) => s.setActiveTab);
  const closeTab = useWorkspaceStore((s) => s.closeTab);
  const reorderTabs = useWorkspaceStore((s) => s.reorderTabs);
  const toggleSplitView = useWorkspaceStore((s) => s.toggleSplitView);
  const setCommandPaletteOpen = useWorkspaceStore((s) => s.setCommandPaletteOpen);
  const undo = useWorkspaceStore((s) => s.undo);
  const redo = useWorkspaceStore((s) => s.redo);

  const updateStatus = useUpdateStore((s) => s.status);
  const availableVersion = useUpdateStore((s) => s.availableVersion);
  const openUpdateModal = useUpdateStore((s) => s.openUpdateModal);
  const checkForUpdates = useUpdateStore((s) => s.checkForUpdates);

  const [dragTabIdx, setDragTabIdx] = useState<number | null>(null);
  const activeTab = useActiveTab();

  const handleOpenDialog = async () => {
    const sources = await bridge.openPdfDialog(true);
    for (const src of sources) {
      const res = await openPdfSourceAsTab(src);
      if (!res.ok && res.needsPassword) {
        onPasswordPrompt(src);
      }
    }
  };

  const handleCloseTab = async (e: React.MouseEvent, tabId: string) => {
    e.stopPropagation();
    const target = tabs.find((item) => item.id === tabId);
    if (target?.isDirty) {
      const msg =
        lang === 'vi'
          ? `Tài liệu "${target.name}" có thay đổi chưa lưu. Đóng tab và bỏ qua thay đổi?`
          : `"${target.name}" has unsaved changes. Close tab and discard changes?`;
      if (!(await bridge.confirmDialog(msg, 'MinPDF'))) return;
    }
    closeTab(tabId);
  };

  return (
    <header
      className="relative z-40 px-3 pt-2.5 pb-1 select-none"
      onMouseDown={(e) => {
        if (bridge.isDesktop && (e.target as HTMLElement).dataset.dragRegion === 'true') {
          bridge.windowStartDragging();
        }
      }}
    >
      <div
        data-drag-region="true"
        className="glass-island rounded-2xl h-12 px-3 flex items-center justify-between gap-2"
      >
        {/* Left: MinPDF Prism Emblem + Draggable Multi-Tab Strip */}
        <div className="flex items-center gap-2 min-w-0 flex-1" data-drag-region="true">
          <div className="flex items-center pr-2.5 border-r border-white/10 shrink-0">
            <MinPdfLogo
              variant="lockup"
              size={30}
              subtitle={bridge.isDesktop ? 'Obsidian Rust' : 'Obsidian Glass'}
            />
          </div>

          {/* Open Document Tabs (Drag to Reorder) */}
          <div className="flex items-center gap-1.5 overflow-x-auto no-scrollbar py-1 min-w-0">
            {tabs.map((tab, idx) => {
              const isActive = tab.id === activeTabId;
              return (
                <button
                  key={tab.id}
                  draggable
                  onDragStart={() => setDragTabIdx(idx)}
                  onDragOver={(e) => e.preventDefault()}
                  onDrop={() => {
                    if (dragTabIdx !== null && dragTabIdx !== idx) {
                      reorderTabs(dragTabIdx, idx);
                    }
                    setDragTabIdx(null);
                  }}
                  onClick={() => setActiveTab(tab.id)}
                  className={`group flex items-center gap-2 px-3 py-1.5 rounded-xl text-xs font-medium max-w-[210px] shrink-0 transition-all border ${
                    isActive
                      ? 'bg-gradient-to-r from-[#22D3EE]/18 to-[#3B82F6]/16 text-[#E2E8F0] border-[#22D3EE]/50 shadow-[0_0_18px_-4px_rgba(34,211,238,0.45)]'
                      : 'bg-[#05070D]/45 text-[#94A3B8] border-white/5 hover:border-[#22D3EE]/25 hover:text-[#E2E8F0]'
                  }`}
                >
                  <FileText
                    className={`w-3.5 h-3.5 shrink-0 ${
                      isActive ? 'text-[#22D3EE]' : 'text-[#64748B]'
                    }`}
                  />
                  <span className="truncate">{tab.name}</span>
                  {tab.isDirty && (
                    <span
                      title={t.app.unsaved}
                      className="w-1.5 h-1.5 rounded-full bg-[#22D3EE] shadow-[0_0_8px_#22D3EE] shrink-0"
                    />
                  )}
                  <span
                    role="button"
                    aria-label={t.app.closeTab}
                    onClick={(e) => handleCloseTab(e, tab.id)}
                    className="p-0.5 rounded-md opacity-60 hover:opacity-100 hover:bg-white/10 transition"
                  >
                    <X className="w-3 h-3" />
                  </span>
                </button>
              );
            })}

            <button
              onClick={handleOpenDialog}
              title={t.app.openPdf}
              className="glass-pill-btn w-7 h-7 rounded-xl shrink-0"
            >
              <Plus className="w-3.5 h-3.5 text-[#22D3EE]" />
            </button>
          </div>
        </div>

        {/* Right: Quick Action Controls + Window Controls */}
        <div className="flex items-center gap-1.5 shrink-0">
          {activeTab && (
            <>
              <button
                onClick={() => undo()}
                disabled={activeTab.undoStack.length === 0}
                title={`${t.app.undo} (Ctrl+Z)`}
                className="glass-pill-btn w-8 h-8 rounded-xl"
              >
                <Undo2 className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => redo()}
                disabled={activeTab.redoStack.length === 0}
                title={`${t.app.redo} (Ctrl+Y)`}
                className="glass-pill-btn w-8 h-8 rounded-xl"
              >
                <Redo2 className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => saveActiveTab(false)}
                disabled={isSaving}
                title={`${t.app.save} (Ctrl+S)`}
                className={`glass-pill-btn h-8 px-2.5 rounded-xl text-xs font-medium ${
                  activeTab.isDirty ? 'border-[#22D3EE]/50 text-[#22D3EE]' : ''
                }`}
              >
                <Save className="w-3.5 h-3.5" />
                <span className="hidden xl:inline">
                  {isSaving ? t.app.saving : t.app.save}
                </span>
              </button>
              <button
                onClick={() => printActiveDocument(activeTab)}
                title={`${t.app.print} (Ctrl+P)`}
                className="glass-pill-btn w-8 h-8 rounded-xl"
              >
                <Printer className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={toggleSplitView}
                data-active={splitView}
                title={t.app.splitView}
                className="glass-pill-btn w-8 h-8 rounded-xl"
              >
                <Columns2 className="w-3.5 h-3.5" />
              </button>
            </>
          )}

          {!activeTab && (
            <button
              onClick={handleOpenDialog}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs font-medium"
            >
              <FolderOpen className="w-3.5 h-3.5 text-[#22D3EE]" />
              <span>{t.app.openPdf}</span>
            </button>
          )}

          {updateStatus === 'available' && availableVersion ? (
            <button
              onClick={openUpdateModal}
              title={t.updater.updateBadgeTitle}
              className="glass-pill-btn h-8 px-2.5 rounded-xl text-xs font-semibold border-[#22D3EE]/60 text-[#22D3EE] shadow-[0_0_16px_-4px_rgba(34,211,238,0.55)]"
            >
              <span className="w-2 h-2 rounded-full bg-[#22D3EE] animate-pulse" />
              <Download className="w-3.5 h-3.5" />
              <span className="hidden md:inline font-mono">v{availableVersion}</span>
            </button>
          ) : (
            <button
              onClick={() => checkForUpdates({ silent: false })}
              title={t.updater.checkForUpdates}
              className="glass-pill-btn w-8 h-8 rounded-xl"
            >
              <Download
                className={`w-3.5 h-3.5 ${
                  updateStatus === 'checking' ? 'text-[#22D3EE] animate-bounce' : 'text-[#94A3B8]'
                }`}
              />
            </button>
          )}

          <button
            onClick={() => setCommandPaletteOpen(true)}
            title={t.app.commandPalette}
            className="glass-pill-btn h-8 px-2.5 rounded-xl text-xs"
          >
            <Command className="w-3.5 h-3.5 text-[#22D3EE]" />
            <span className="hidden lg:inline text-[#94A3B8]">Ctrl+K</span>
          </button>

          <button
            onClick={() => setLanguage(lang === 'vi' ? 'en' : 'vi')}
            title="Chuyển ngôn ngữ / Switch Language"
            className="glass-pill-btn h-8 px-2.5 rounded-xl text-[11px] font-semibold tracking-wider"
          >
            <Languages className="w-3.5 h-3.5 text-[#3B82F6]" />
            <span>{lang.toUpperCase()}</span>
          </button>

          {bridge.isDesktop && (
            <div className="flex items-center gap-1 pl-1.5 ml-1 border-l border-white/10">
              <button
                onClick={() => bridge.windowMinimize()}
                className="glass-pill-btn w-7 h-7 rounded-lg"
                aria-label="Minimize"
              >
                <Minus className="w-3.5 h-3.5" />
              </button>
              <button
                onClick={() => bridge.windowToggleMaximize()}
                className="glass-pill-btn w-7 h-7 rounded-lg"
                aria-label="Maximize"
              >
                <Maximize2 className="w-3 h-3" />
              </button>
              <button
                onClick={() => bridge.windowClose()}
                className="glass-pill-btn w-7 h-7 rounded-lg hover:!bg-rose-500/25 hover:!border-rose-400/50 hover:!text-rose-200"
                aria-label="Close"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </div>
          )}
        </div>
      </div>
    </header>
  );
};
