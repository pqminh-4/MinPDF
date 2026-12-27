import React, { useEffect, useState } from 'react';
import {
  Columns2,
  Command,
  Download,
  Edit3,
  Eye,
  FileSignature,
  FileText,
  FolderOpen,
  Highlighter,
  Keyboard,
  Languages,
  Layers,
  Maximize2,
  Minus,
  Moon,
  Plus,
  Printer,
  Redo2,
  Save,
  Search,
  ShieldAlert,
  Sparkles,
  Sun,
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
import { MODE_SHORTCUT_HINT } from '@/services/shortcuts/shortcutRegistry';
import type { WorkspaceMode } from '@/types/pdf';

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
  const mode = useWorkspaceStore((s) => s.mode);
  const splitView = useWorkspaceStore((s) => s.splitView);
  const isSaving = useWorkspaceStore((s) => s.isSaving);
  const setActiveTab = useWorkspaceStore((s) => s.setActiveTab);
  const closeTab = useWorkspaceStore((s) => s.closeTab);
  const reorderTabs = useWorkspaceStore((s) => s.reorderTabs);
  const setMode = useWorkspaceStore((s) => s.setMode);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const toggleSplitView = useWorkspaceStore((s) => s.toggleSplitView);
  const setCommandPaletteOpen = useWorkspaceStore((s) => s.setCommandPaletteOpen);
  const undo = useWorkspaceStore((s) => s.undo);
  const redo = useWorkspaceStore((s) => s.redo);

  const updateStatus = useUpdateStore((s) => s.status);
  const availableVersion = useUpdateStore((s) => s.availableVersion);
  const openUpdateModal = useUpdateStore((s) => s.openUpdateModal);
  const checkForUpdates = useUpdateStore((s) => s.checkForUpdates);

  const [dragTabIdx, setDragTabIdx] = useState<number | null>(null);
  const [surfaceTheme, setSurfaceTheme] = useState<'dark' | 'light'>(() => {
    try {
      return window.localStorage.getItem('minpdf-ui-theme') === 'light' ? 'light' : 'dark';
    } catch {
      return 'dark';
    }
  });

  useEffect(() => {
    document.documentElement.setAttribute('data-theme', surfaceTheme);
    document.documentElement.classList.toggle('dark', surfaceTheme === 'dark');
    try {
      window.localStorage.setItem('minpdf-ui-theme', surfaceTheme);
    } catch {
      // ignore
    }
  }, [surfaceTheme]);

  const activeTab = useActiveTab();

  const modes: Array<{ id: WorkspaceMode; label: string; icon: React.ReactNode }> = [
    { id: 'view', label: t.modes.view, icon: <Eye className="w-3.5 h-3.5" /> },
    { id: 'annotate', label: t.modes.annotate, icon: <Highlighter className="w-3.5 h-3.5" /> },
    { id: 'edit', label: t.modes.edit, icon: <Edit3 className="w-3.5 h-3.5" /> },
    { id: 'organize', label: t.modes.organize, icon: <Layers className="w-3.5 h-3.5" /> },
    { id: 'forms', label: t.modes.forms, icon: <FileSignature className="w-3.5 h-3.5" /> },
    { id: 'security', label: t.modes.security, icon: <ShieldAlert className="w-3.5 h-3.5" /> },
  ];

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
      data-drag-region="true"
      className="glass-header-bar relative z-40 h-11 px-3 flex items-center justify-between gap-2 select-none shrink-0"
      onMouseDown={(e) => {
        if (bridge.isDesktop && (e.target as HTMLElement).dataset.dragRegion === 'true') {
          bridge.windowStartDragging();
        }
      }}
    >
      {/* Left Zone: Brand Emblem + Integrated Borderless Tabs */}
      <div className="flex items-center gap-2 min-w-0 flex-1" data-drag-region="true">
        {!activeTab ? (
          <div className="shrink-0 pl-0.5">
            <MinPdfLogo
              variant="lockup"
              size={25}
              subtitle={bridge.isDesktop ? 'Rust Core' : 'Editorial Studio'}
            />
          </div>
        ) : (
          <>
            <div className="shrink-0 pl-0.5 pr-1.5 border-r border-white/[0.08]">
              <MinPdfLogo variant="mark" size={24} />
            </div>

            <div className="flex items-center gap-1 overflow-x-auto no-scrollbar min-w-0 py-0.5">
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
                    title={tab.name}
                    className={`group flex items-center gap-1.5 h-7 px-2.5 rounded-lg text-[11.5px] font-medium max-w-[180px] shrink-0 border ${
                      isActive
                        ? 'bg-[var(--surface-hover)] text-[var(--chrome-platinum)] border-[var(--border-strong)]'
                        : 'bg-transparent text-[var(--chrome-secondary)] border-transparent hover:bg-[var(--surface-subtle)] hover:text-[var(--chrome-platinum)]'
                    }`}
                  >
                    <FileText
                      className={`w-3.5 h-3.5 shrink-0 ${
                        isActive ? 'text-[var(--accent-primary-soft)]' : 'text-[var(--chrome-muted)]'
                      }`}
                    />
                    <span className="truncate">{tab.name}</span>
                    {tab.isDirty && (
                      <span
                        title={t.app.unsaved}
                        className="w-1.5 h-1.5 rounded-full bg-[var(--accent-primary)] shrink-0"
                      />
                    )}
                    <span
                      role="button"
                      aria-label={t.app.closeTab}
                      onClick={(e) => handleCloseTab(e, tab.id)}
                      className={`p-0.5 rounded transition ${
                        isActive
                          ? 'opacity-65 hover:opacity-100 hover:bg-white/10'
                          : 'opacity-0 group-hover:opacity-70 hover:!opacity-100 hover:bg-white/10'
                      }`}
                    >
                      <X className="w-3 h-3" />
                    </span>
                  </button>
                );
              })}

              <button
                onClick={handleOpenDialog}
                title={`${t.app.openPdf} (Ctrl+O)`}
                className="glass-ghost-btn w-7 h-7 rounded-lg shrink-0"
              >
                <Plus className="w-3.5 h-3.5" />
              </button>
            </div>
          </>
        )}
      </div>

      {/* Center Zone: Integrated Segmented Mode Switcher (Replaces 2nd Stacked Bar) */}
      {activeTab && (
        <nav
          aria-label="Workspace modes"
          className="glass-segmented rounded-xl shrink-0 max-w-[54vw] overflow-x-auto no-scrollbar"
        >
          {modes.map((m) => {
            const isActive = mode === m.id;
            return (
              <button
                key={m.id}
                data-active={isActive}
                onClick={() => setMode(m.id)}
                title={`${m.label} (${MODE_SHORTCUT_HINT[m.id]})`}
                className="glass-ghost-btn h-7 px-2 xl:px-2.5 rounded-[9px] text-[11.5px] font-medium shrink-0"
              >
                <span className={isActive ? 'text-[var(--accent-primary-soft)]' : 'text-current'}>{m.icon}</span>
                <span className="hidden lg:inline">{m.label}</span>
              </button>
            );
          })}
        </nav>
      )}

      {/* Right Zone: Quiet Ghost Actions + Window Controls */}
      <div className="flex items-center gap-0.5 shrink-0">
        {activeTab ? (
          <>
            <button
              onClick={() => undo()}
              disabled={activeTab.undoStack.length === 0}
              title={`${t.app.undo} (Ctrl+Z)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Undo2 className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={() => redo()}
              disabled={activeTab.redoStack.length === 0}
              title={`${t.app.redo} (Ctrl+Y)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Redo2 className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={() => saveActiveTab(false)}
              disabled={isSaving}
              data-active={activeTab.isDirty}
              title={`${t.app.save} (Ctrl+S)`}
              className="glass-ghost-btn h-7 px-2 rounded-lg text-[11.5px] font-medium"
            >
              <Save className={`w-3.5 h-3.5 ${activeTab.isDirty ? 'text-[var(--accent-primary-soft)]' : ''}`} />
              <span className="hidden 2xl:inline">
                {isSaving ? t.app.saving : t.app.save}
              </span>
            </button>
            <button
              onClick={() => printActiveDocument(activeTab)}
              title={`${t.app.print} (Ctrl+P)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Printer className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={toggleSplitView}
              data-active={splitView}
              title={`${t.app.splitView} (Ctrl+\\)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Columns2 className={`w-3.5 h-3.5 ${splitView ? 'text-[var(--accent-primary-soft)]' : ''}`} />
            </button>

            <div className="w-px h-3.5 bg-white/[0.09] mx-1" />

            <button
              onClick={() => {
                setRightDock(true, 'search');
                window.setTimeout(() => {
                  window.dispatchEvent(new CustomEvent('minpdf-focus-search'));
                }, 40);
              }}
              title={`${t.docks.search} (Ctrl+F)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Search className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={() => setActiveModal('convert')}
              title={`${t.organizer.convertCompress} (Alt+C)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Sparkles className="w-3.5 h-3.5" />
            </button>
          </>
        ) : (
          <button
            onClick={handleOpenDialog}
            className="glass-ghost-btn h-7 px-2.5 rounded-lg text-xs font-medium"
          >
            <FolderOpen className="w-3.5 h-3.5 text-[var(--accent-primary-soft)]" />
            <span>{t.app.openPdf}</span>
          </button>
        )}

        <div className="w-px h-3.5 bg-white/[0.09] mx-1" />

        {updateStatus === 'available' && availableVersion ? (
          <button
            onClick={openUpdateModal}
            data-active="true"
            title={t.updater.updateBadgeTitle}
            className="glass-ghost-btn h-7 px-2 rounded-lg text-[11px] font-semibold text-[var(--accent-primary-soft)]"
          >
            <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-primary)] animate-pulse" />
            <Download className="w-3.5 h-3.5 text-[var(--accent-primary-soft)]" />
            <span className="hidden md:inline font-mono tabular-nums">v{availableVersion}</span>
          </button>
        ) : (
          <button
            onClick={() => checkForUpdates({ silent: false })}
            title={t.updater.checkForUpdates}
            className="glass-ghost-btn w-7 h-7 rounded-lg"
          >
            <Download
              className={`w-3.5 h-3.5 ${
                updateStatus === 'checking' ? 'text-[var(--accent-primary-soft)] animate-bounce' : ''
              }`}
            />
          </button>
        )}

        <button
          type="button"
          onClick={() => setSurfaceTheme((prev) => (prev === 'dark' ? 'light' : 'dark'))}
          title={surfaceTheme === 'dark' ? 'Warm Paper Light' : 'Espresso Slate Dark'}
          aria-label="Toggle Light/Dark theme"
          className="glass-ghost-btn w-7 h-7 rounded-lg"
        >
          {surfaceTheme === 'dark' ? (
            <Sun className="w-3.5 h-3.5 text-amber-400" />
          ) : (
            <Moon className="w-3.5 h-3.5 text-[#5a534a]" />
          )}
        </button>

        <button
          onClick={() => setActiveModal('shortcuts')}
          title={lang === 'vi' ? 'Bảng phím tắt (Ctrl+/ hoặc ?)' : 'Keyboard Shortcuts (Ctrl+/ or ?)'}
          aria-label={lang === 'vi' ? 'Bảng phím tắt' : 'Keyboard Shortcuts'}
          className="glass-ghost-btn w-7 h-7 rounded-lg"
        >
          <Keyboard className="w-3.5 h-3.5" />
        </button>

        <button
          onClick={() => setCommandPaletteOpen(true)}
          title={t.app.commandPalette}
          className="glass-ghost-btn h-7 px-2 rounded-lg text-[11px]"
        >
          <Command className="w-3.5 h-3.5" />
          <span className="hidden 2xl:inline font-mono text-[#64748B]">Ctrl+K</span>
        </button>

        <button
          onClick={() => setLanguage(lang === 'vi' ? 'en' : 'vi')}
          title="Chuyển ngôn ngữ / Switch Language"
          className="glass-ghost-btn h-7 px-2 rounded-lg text-[11px] font-semibold tracking-wider"
        >
          <Languages className="w-3.5 h-3.5" />
          <span>{lang.toUpperCase()}</span>
        </button>

        {bridge.isDesktop && (
          <div className="flex items-center gap-0.5 pl-1.5 ml-1 border-l border-white/[0.08]">
            <button
              onClick={() => bridge.windowMinimize()}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
              aria-label="Minimize"
            >
              <Minus className="w-3.5 h-3.5" />
            </button>
            <button
              onClick={() => bridge.windowToggleMaximize()}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
              aria-label="Maximize"
            >
              <Maximize2 className="w-3 h-3" />
            </button>
            <button
              onClick={() => bridge.windowClose()}
              className="glass-ghost-btn w-7 h-7 rounded-lg hover:!bg-rose-500/20 hover:!text-rose-300"
              aria-label="Close"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}
      </div>
    </header>
  );
};
