import React, { useEffect, useState } from 'react';
import {
  Columns2,
  Command,
  Copy,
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
  MoreHorizontal,
  Plus,
  Printer,
  Redo2,
  Save,
  Search,
  Settings,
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
  openPdfWithFeedback,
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
  const [isWindowMaximized, setIsWindowMaximized] = useState(false);
  const [overflowMenuOpen, setOverflowMenuOpen] = useState(false);
  const [tabContextMenu, setTabContextMenu] = useState<{
    tabId: string;
    x: number;
    y: number;
  } | null>(null);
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

  // P2-03: Keep Maximize / Restore window icon synced with native Tauri window state
  useEffect(() => {
    if (!bridge.isDesktop) return;
    const syncMax = () => {
      void bridge.windowIsMaximized().then((m) => setIsWindowMaximized(m));
    };
    syncMax();
    window.addEventListener('resize', syncMax);
    return () => window.removeEventListener('resize', syncMax);
  }, [bridge]);

  useEffect(() => {
    if (!overflowMenuOpen && !tabContextMenu) return;
    const closeMenus = () => {
      setOverflowMenuOpen(false);
      setTabContextMenu(null);
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === 'Escape') closeMenus();
    };
    window.addEventListener('mousedown', closeMenus);
    window.addEventListener('keydown', onKey);
    return () => {
      window.removeEventListener('mousedown', closeMenus);
      window.removeEventListener('keydown', onKey);
    };
  }, [overflowMenuOpen, tabContextMenu]);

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
      await openPdfWithFeedback(src, onPasswordPrompt);
    }
  };

  const handleCloseTabById = async (tabId: string) => {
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

  const handleCloseTab = async (e: React.MouseEvent, tabId: string) => {
    e.stopPropagation();
    await handleCloseTabById(tabId);
  };

  const handleCloseOtherTabs = async (keepTabId: string) => {
    const others = tabs.filter((item) => item.id !== keepTabId);
    const dirtyOthers = others.filter((item) => item.isDirty);
    if (dirtyOthers.length > 0) {
      const msg =
        lang === 'vi'
          ? `Có ${dirtyOthers.length} tab khác chứa thay đổi chưa lưu. Vẫn đóng các tab đó?`
          : `${dirtyOthers.length} other tab(s) have unsaved changes. Close them anyway?`;
      if (!(await bridge.confirmDialog(msg, 'MinPDF'))) return;
    }
    for (const item of others) {
      closeTab(item.id);
    }
    setActiveTab(keepTabId);
  };

  const handleDragMouseDown = (e: React.MouseEvent) => {
    if (!bridge.isDesktop || e.button !== 0) return;
    const target = e.target as HTMLElement;
    if (target.closest('button, a, input, [role="tab"], [role="menu"]')) return;
    if (target.dataset.dragRegion === 'true' || target.hasAttribute('data-tauri-drag-region')) {
      void bridge.windowStartDragging();
    }
  };

  const handleDragDoubleClick = (e: React.MouseEvent) => {
    if (!bridge.isDesktop) return;
    const target = e.target as HTMLElement;
    if (target.closest('button, a, input, [role="tab"], [role="menu"]')) return;
    void bridge.windowToggleMaximize().then(() =>
      bridge.windowIsMaximized().then((m) => setIsWindowMaximized(m))
    );
  };

  return (
    <header
      data-drag-region="true"
      data-tauri-drag-region
      className="glass-header-bar relative z-40 h-11 px-3 flex items-center justify-between gap-2 select-none shrink-0"
      onMouseDown={handleDragMouseDown}
      onDoubleClick={handleDragDoubleClick}
    >
      {/* Left Zone: Brand Emblem + Integrated Borderless Tabs */}
      <div
        className="flex items-center gap-2 min-w-0 flex-1"
        data-drag-region="true"
        data-tauri-drag-region
      >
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
            <div className="shrink-0 pl-0.5 pr-1.5 border-r border-[var(--border-hairline)]">
              <MinPdfLogo variant="mark" size={24} />
            </div>

            <div
              role="tablist"
              data-drag-region="true"
              data-tauri-drag-region
              className="flex items-center gap-1 overflow-x-auto no-scrollbar min-w-0 flex-1 py-0.5"
            >
              {tabs.map((tab, idx) => {
                const isActive = tab.id === activeTabId;
                return (
                  <div
                    key={tab.id}
                    role="tab"
                    tabIndex={0}
                    aria-selected={isActive}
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
                    onKeyDown={(e) => {
                      if (e.key === 'Enter' || e.key === ' ') {
                        e.preventDefault();
                        setActiveTab(tab.id);
                      }
                    }}
                    onContextMenu={(e) => {
                      e.preventDefault();
                      e.stopPropagation();
                      setTabContextMenu({ tabId: tab.id, x: e.clientX, y: e.clientY });
                    }}
                    title={tab.name}
                    className={`group flex items-center gap-1.5 h-7 px-2.5 rounded-lg text-[11.5px] font-medium max-w-[180px] shrink-0 border cursor-pointer ${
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
                    <button
                      type="button"
                      aria-label={t.app.closeTab}
                      onClick={(e) => handleCloseTab(e, tab.id)}
                      className={`p-0.5 rounded transition ${
                        isActive
                          ? 'opacity-70 hover:opacity-100 hover:bg-[var(--surface-hover)]'
                          : 'opacity-0 group-hover:opacity-75 hover:!opacity-100 hover:bg-[var(--surface-hover)]'
                      }`}
                    >
                      <X className="w-3 h-3" />
                    </button>
                  </div>
                );
              })}

              <button
                type="button"
                onClick={handleOpenDialog}
                title={`${t.app.openPdf} (Ctrl+O)`}
                aria-label={t.app.openPdf}
                className="glass-ghost-btn w-7 h-7 rounded-lg shrink-0"
              >
                <Plus className="w-3.5 h-3.5" />
              </button>
            </div>
          </>
        )}
      </div>

      {/* Center Zone: Integrated Segmented Mode Switcher (Compact at 1024px/150% HiDPI via xl:inline) */}
      {activeTab && (
        <nav
          aria-label="Workspace modes"
          className="glass-segmented rounded-xl shrink-0 max-w-[46vw] overflow-x-auto no-scrollbar"
        >
          {modes.map((m) => {
            const isActive = mode === m.id;
            return (
              <button
                key={m.id}
                type="button"
                data-active={isActive}
                onClick={() => setMode(m.id)}
                title={`${m.label} (${MODE_SHORTCUT_HINT[m.id]})`}
                className="glass-ghost-btn h-7 px-2 xl:px-2.5 rounded-[9px] text-[11.5px] font-medium shrink-0"
              >
                <span className={isActive ? 'text-[var(--accent-primary-soft)]' : 'text-current'}>
                  {m.icon}
                </span>
                <span className="hidden xl:inline">{m.label}</span>
              </button>
            );
          })}
        </nav>
      )}

      {/* Right Zone: Quiet Ghost Actions + Overflow Menu (<1280px) + Window Controls */}
      <div className="flex items-center gap-0.5 shrink-0">
        {activeTab ? (
          <>
            <button
              type="button"
              onClick={() => undo()}
              disabled={activeTab.undoStack.length === 0}
              title={`${t.app.undo} (Ctrl+Z)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Undo2 className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              onClick={() => redo()}
              disabled={activeTab.redoStack.length === 0}
              title={`${t.app.redo} (Ctrl+Y)`}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
            >
              <Redo2 className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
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
              type="button"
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

            <div className="hidden xl:flex items-center gap-0.5">
              <button
                type="button"
                onClick={() => printActiveDocument(activeTab)}
                title={`${t.app.print} (Ctrl+P)`}
                className="glass-ghost-btn w-7 h-7 rounded-lg"
              >
                <Printer className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                onClick={toggleSplitView}
                data-active={splitView}
                title={`${t.app.splitView} (Ctrl+\\)`}
                className="glass-ghost-btn w-7 h-7 rounded-lg"
              >
                <Columns2 className={`w-3.5 h-3.5 ${splitView ? 'text-[var(--accent-primary-soft)]' : ''}`} />
              </button>
              <button
                type="button"
                onClick={() => setActiveModal('convert')}
                title={`${t.organizer.convertCompress} (Alt+C)`}
                className="glass-ghost-btn w-7 h-7 rounded-lg"
              >
                <Sparkles className="w-3.5 h-3.5" />
              </button>
            </div>
          </>
        ) : (
          <button
            type="button"
            onClick={handleOpenDialog}
            className="glass-ghost-btn h-7 px-2.5 rounded-lg text-xs font-medium"
          >
            <FolderOpen className="w-3.5 h-3.5 text-[var(--accent-primary-soft)]" />
            <span>{t.app.openPdf}</span>
          </button>
        )}

        <div className="w-px h-3.5 bg-[var(--border-hairline)] mx-1" />

        {updateStatus === 'available' && availableVersion ? (
          <button
            type="button"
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
            type="button"
            onClick={() => checkForUpdates({ silent: false })}
            title={t.updater.checkForUpdates}
            className="hidden xl:inline-flex glass-ghost-btn w-7 h-7 rounded-lg"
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

        <div className="hidden xl:flex items-center gap-0.5">
          <button
            type="button"
            onClick={() => setActiveModal('settings')}
            title={lang === 'vi' ? 'Cài đặt ứng dụng (Ctrl+,)' : 'Settings (Ctrl+,)'}
            aria-label={lang === 'vi' ? 'Cài đặt ứng dụng' : 'Settings'}
            className="glass-ghost-btn w-7 h-7 rounded-lg"
          >
            <Settings className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setActiveModal('shortcuts')}
            title={lang === 'vi' ? 'Bảng phím tắt (Ctrl+/ hoặc ?)' : 'Keyboard Shortcuts (Ctrl+/ or ?)'}
            aria-label={lang === 'vi' ? 'Bảng phím tắt' : 'Keyboard Shortcuts'}
            className="glass-ghost-btn w-7 h-7 rounded-lg"
          >
            <Keyboard className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => setCommandPaletteOpen(true)}
            title={t.app.commandPalette}
            className="glass-ghost-btn h-7 px-2 rounded-lg text-[11px]"
          >
            <Command className="w-3.5 h-3.5" />
            <span className="hidden 2xl:inline font-mono text-[var(--chrome-muted)]">Ctrl+K</span>
          </button>
          <button
            type="button"
            onClick={() => setLanguage(lang === 'vi' ? 'en' : 'vi')}
            title="Chuyển ngôn ngữ / Switch Language"
            className="glass-ghost-btn h-7 px-2 rounded-lg text-[11px] font-semibold tracking-wider"
          >
            <Languages className="w-3.5 h-3.5" />
            <span>{lang.toUpperCase()}</span>
          </button>
        </div>

        {/* Compact overflow popover for <=1279px viewports (1024px / 150% HiDPI) */}
        <div className="relative xl:hidden" onMouseDown={(e) => e.stopPropagation()}>
          <button
            type="button"
            onClick={() => setOverflowMenuOpen((v) => !v)}
            aria-label={lang === 'vi' ? 'Tác vụ bổ sung' : 'More actions'}
            className="glass-ghost-btn w-7 h-7 rounded-lg"
          >
            <MoreHorizontal className="w-4 h-4" />
          </button>
          {overflowMenuOpen && (
            <div
              role="menu"
              className="absolute right-0 top-9 z-60 w-52 glass-modal rounded-2xl p-1.5 flex flex-col gap-0.5 shadow-2xl animate-glass-in"
            >
              {activeTab && (
                <>
                  <button
                    type="button"
                    onClick={() => {
                      setOverflowMenuOpen(false);
                      void printActiveDocument(activeTab);
                    }}
                    className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
                  >
                    <Printer className="w-3.5 h-3.5" />
                    <span>{t.app.print}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setOverflowMenuOpen(false);
                      toggleSplitView();
                    }}
                    className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
                  >
                    <Columns2 className="w-3.5 h-3.5" />
                    <span>{t.app.splitView}</span>
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      setOverflowMenuOpen(false);
                      setActiveModal('convert');
                    }}
                    className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
                  >
                    <Sparkles className="w-3.5 h-3.5" />
                    <span>{t.organizer.convertCompress}</span>
                  </button>
                  <div className="my-1 h-px bg-[var(--border-hairline)]" />
                </>
              )}
              <button
                type="button"
                onClick={() => {
                  setOverflowMenuOpen(false);
                  setActiveModal('settings');
                }}
                className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
              >
                <Settings className="w-3.5 h-3.5" />
                <span>{lang === 'vi' ? 'Cài đặt (Ctrl+,)' : 'Settings (Ctrl+,)'}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setOverflowMenuOpen(false);
                  setActiveModal('shortcuts');
                }}
                className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
              >
                <Keyboard className="w-3.5 h-3.5" />
                <span>{lang === 'vi' ? 'Bảng phím tắt' : 'Keyboard Shortcuts'}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setOverflowMenuOpen(false);
                  setCommandPaletteOpen(true);
                }}
                className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
              >
                <Command className="w-3.5 h-3.5" />
                <span>{t.app.commandPalette}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setOverflowMenuOpen(false);
                  checkForUpdates({ silent: false });
                }}
                className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
              >
                <Download className="w-3.5 h-3.5" />
                <span>{t.updater.checkForUpdates}</span>
              </button>
              <button
                type="button"
                onClick={() => {
                  setOverflowMenuOpen(false);
                  setLanguage(lang === 'vi' ? 'en' : 'vi');
                }}
                className="w-full flex items-center gap-2.5 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
              >
                <Languages className="w-3.5 h-3.5" />
                <span>{lang === 'vi' ? 'English (EN)' : 'Tiếng Việt (VI)'}</span>
              </button>
            </div>
          )}
        </div>

        {bridge.isDesktop && (
          <div className="flex items-center gap-0.5 pl-1.5 ml-1 border-l border-[var(--border-hairline)]">
            <button
              type="button"
              onClick={() => bridge.windowMinimize()}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
              aria-label="Minimize"
            >
              <Minus className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              onClick={() => {
                void bridge.windowToggleMaximize().then(() =>
                  bridge.windowIsMaximized().then((m) => setIsWindowMaximized(m))
                );
              }}
              className="glass-ghost-btn w-7 h-7 rounded-lg"
              aria-label={isWindowMaximized ? 'Restore' : 'Maximize'}
              title={isWindowMaximized ? (lang === 'vi' ? 'Thu nhỏ kích thước' : 'Restore') : (lang === 'vi' ? 'Phóng to cửa sổ' : 'Maximize')}
            >
              {isWindowMaximized ? (
                <Copy className="w-3 h-3" />
              ) : (
                <Maximize2 className="w-3 h-3" />
              )}
            </button>
            <button
              type="button"
              onClick={() => bridge.windowClose()}
              className="glass-ghost-btn w-7 h-7 rounded-lg hover:!bg-rose-500/20 hover:!text-rose-300"
              aria-label="Close"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        )}
      </div>

      {/* Right-Click Tab Context Menu */}
      {tabContextMenu && (
        <div
          role="menu"
          onMouseDown={(e) => e.stopPropagation()}
          style={{
            left: Math.max(8, Math.min(window.innerWidth - 200, tabContextMenu.x)),
            top: Math.min(window.innerHeight - 130, tabContextMenu.y),
          }}
          className="fixed z-60 w-48 glass-modal rounded-2xl p-1.5 flex flex-col gap-0.5 shadow-2xl animate-glass-in"
        >
          <button
            type="button"
            onClick={() => {
              const id = tabContextMenu.tabId;
              setTabContextMenu(null);
              void handleCloseTabById(id);
            }}
            className="w-full flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
          >
            <X className="w-3.5 h-3.5 text-rose-400" />
            <span>{lang === 'vi' ? 'Đóng tab này' : 'Close tab'}</span>
          </button>
          {tabs.length > 1 && (
            <button
              type="button"
              onClick={() => {
                const id = tabContextMenu.tabId;
                setTabContextMenu(null);
                void handleCloseOtherTabs(id);
              }}
              className="w-full flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
            >
              <X className="w-3.5 h-3.5 text-[var(--chrome-secondary)]" />
              <span>{lang === 'vi' ? 'Đóng các tab khác' : 'Close other tabs'}</span>
            </button>
          )}
          <button
            type="button"
            onClick={() => {
              setActiveTab(tabContextMenu.tabId);
              setTabContextMenu(null);
              toggleSplitView();
            }}
            className="w-full flex items-center gap-2 px-3 py-1.5 rounded-lg text-xs text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)] text-left"
          >
            <Columns2 className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
            <span>{t.app.splitView}</span>
          </button>
        </div>
      )}
    </header>
  );
};
