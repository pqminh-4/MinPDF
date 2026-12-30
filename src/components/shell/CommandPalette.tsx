import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Columns2,
  Command,
  Download,
  FileSignature,
  FolderOpen,
  GitMerge,
  Highlighter,
  Keyboard,
  Layers,
  Lock,
  Maximize2,
  Moon,
  MoveHorizontal,
  Play,
  Printer,
  RotateCcw,
  RotateCw,
  Save,
  ScanText,
  Search,
  Settings,
  Sparkles,
  Sun,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  openPdfWithFeedback,
  openSampleDocument,
  printActiveDocument,
  saveActiveTab,
} from '@/services/pdf/documentActions';

interface CommandPaletteProps {
  onJumpToPage: (page: number) => void;
  onPasswordPrompt: (source: {
    name: string;
    bytes: Uint8Array;
    filePath?: string;
    fileHandle?: FileSystemFileHandle;
  }) => void;
}

interface CommandItem {
  id: string;
  label: string;
  keywords: string;
  shortcut?: string;
  icon: React.ReactNode;
  run: () => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  onJumpToPage,
  onPasswordPrompt,
}) => {
  const { t, lang, setLanguage } = useTranslation();
  const isOpen = useWorkspaceStore((s) => s.commandPaletteOpen);
  const setOpen = useWorkspaceStore((s) => s.setCommandPaletteOpen);
  const setMode = useWorkspaceStore((s) => s.setMode);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const paperTheme = useWorkspaceStore((s) => s.paperTheme);
  const setPaperTheme = useWorkspaceStore((s) => s.setPaperTheme);
  const setPresentationMode = useWorkspaceStore((s) => s.setPresentationMode);
  const toggleSplitView = useWorkspaceStore((s) => s.toggleSplitView);
  const rotateView = useWorkspaceStore((s) => s.rotateView);
  const checkForUpdates = useUpdateStore((s) => s.checkForUpdates);
  const activeTab = useActiveTab();

  const [query, setQuery] = useState('');
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  const pendingInitialQueryRef = useRef<string | null>(null);

  useEffect(() => {
    const onOpenWithQuery = (ev: Event) => {
      const detail = (ev as CustomEvent<{ initialQuery?: string }>).detail;
      pendingInitialQueryRef.current = detail?.initialQuery ?? '';
      setOpen(true);
    };
    window.addEventListener('minpdf-open-command-palette', onOpenWithQuery);
    return () => window.removeEventListener('minpdf-open-command-palette', onOpenWithQuery);
  }, [setOpen]);

  useEffect(() => {
    if (isOpen) {
      const initial = pendingInitialQueryRef.current ?? '';
      pendingInitialQueryRef.current = null;
      setQuery(initial);
      setSelectedIdx(0);
      setTimeout(() => {
        inputRef.current?.focus();
        if (initial) {
          const len = initial.length;
          inputRef.current?.setSelectionRange(len, len);
        }
      }, 20);
    }
  }, [isOpen]);

  const commands = useMemo<CommandItem[]>(() => {
    const items: CommandItem[] = [
      {
        id: 'open',
        label: t.app.openPdf,
        keywords: 'open file pdf mo tep',
        shortcut: 'Ctrl+O',
        icon: <FolderOpen className="w-4 h-4 text-[var(--accent-primary)]" />,
        run: async () => {
          const files = await getPlatformBridge().openPdfDialog(true);
          for (const f of files) {
            await openPdfWithFeedback(f, onPasswordPrompt);
          }
        },
      },
      {
        id: 'sample',
        label: t.app.createSample,
        keywords: 'sample demo mau tao',
        icon: <Sparkles className="w-4 h-4 text-[var(--accent-secondary)]" />,
        run: () => openSampleDocument(),
      },
    ];

    if (activeTab) {
      items.push(
        {
          id: 'save',
          label: t.app.save,
          keywords: 'save luu atomic',
          shortcut: 'Ctrl+S',
          icon: <Save className="w-4 h-4 text-emerald-400" />,
          run: () => saveActiveTab(false),
        },
        {
          id: 'save-as',
          label: t.app.saveAs,
          keywords: 'save as luu thanh copy',
          shortcut: 'Ctrl+Shift+S',
          icon: <Save className="w-4 h-4 text-[var(--accent-primary)]" />,
          run: () => saveActiveTab(true),
        },
        {
          id: 'search',
          label: t.docks.search,
          keywords: 'search find regex tim kiem',
          shortcut: 'Ctrl+F',
          icon: <Search className="w-4 h-4 text-[var(--accent-primary)]" />,
          run: () => setRightDock(true, 'search'),
        },
        {
          id: 'dark-paper',
          label:
            paperTheme === 'obsidian'
              ? `${t.view.paperTheme}: ${t.view.paperOriginal}`
              : `${t.view.paperTheme}: ${t.view.paperObsidian}`,
          keywords: 'dark mode invert obsidian paper dem toi',
          shortcut: 'Ctrl+Shift+D',
          icon:
            paperTheme === 'obsidian' ? (
              <Sun className="w-4 h-4 text-amber-300" />
            ) : (
              <Moon className="w-4 h-4 text-[var(--accent-primary)]" />
            ),
          run: () => setPaperTheme(paperTheme === 'obsidian' ? 'original' : 'obsidian'),
        },
        {
          id: 'presentation',
          label: t.app.presentation,
          keywords: 'present slideshow trinh chieu slide f5',
          shortcut: 'F5',
          icon: <Play className="w-4 h-4 text-[var(--accent-primary)]" />,
          run: () => setPresentationMode(true),
        },
        {
          id: 'split',
          label: t.app.splitView,
          keywords: 'split compare chia doi so sanh',
          shortcut: 'Ctrl+\\',
          icon: <Columns2 className="w-4 h-4 text-[var(--accent-secondary)]" />,
          run: () => toggleSplitView(),
        },
        {
          id: 'annotate',
          label: t.modes.annotate,
          keywords: 'annotate highlight draw ink chu thich ve tay',
          shortcut: 'Alt+2',
          icon: <Highlighter className="w-4 h-4 text-amber-300" />,
          run: () => setMode('annotate'),
        },
        {
          id: 'organizer',
          label: t.organizer.title,
          keywords: 'organize reorder rotate delete trang sap xep',
          shortcut: 'Alt+O',
          icon: <Layers className="w-4 h-4 text-[var(--accent-primary)]" />,
          run: () => setActiveModal('organizer'),
        },
        {
          id: 'merge',
          label: t.organizer.mergeSplit,
          keywords: 'merge split combine gop tach',
          shortcut: 'Alt+M',
          icon: <GitMerge className="w-4 h-4 text-[var(--accent-secondary)]" />,
          run: () => setActiveModal('mergeSplit'),
        },
        {
          id: 'signature',
          label: t.signature.title,
          keywords: 'sign signature chu ky dien tu',
          shortcut: 'Alt+S',
          icon: <FileSignature className="w-4 h-4 text-emerald-400" />,
          run: () => setActiveModal('signature'),
        },
        {
          id: 'security',
          label: t.security.title,
          keywords: 'password encrypt redact metadata bao mat khoa',
          shortcut: 'Alt+P',
          icon: <Lock className="w-4 h-4 text-rose-400" />,
          run: () => setActiveModal('security'),
        },
        {
          id: 'ocr',
          label: t.ocr.title,
          keywords: 'ocr scan vietnamese english nhan dien chu',
          shortcut: 'Alt+R',
          icon: <ScanText className="w-4 h-4 text-[var(--accent-primary)]" />,
          run: () => setActiveModal('ocr'),
        },
        {
          id: 'convert',
          label: t.convert.title,
          keywords: 'compress convert export image markdown nen',
          shortcut: 'Alt+C',
          icon: <Sparkles className="w-4 h-4 text-[var(--accent-primary)]" />,
          run: () => setActiveModal('convert'),
        },
        {
          id: 'fit-width',
          label: t.view.fitWidth,
          keywords: 'fit width zoom vua chieu ngang',
          shortcut: 'Ctrl+Shift+1',
          icon: <MoveHorizontal className="w-4 h-4 text-[var(--accent-primary)]" />,
          run: () =>
            window.dispatchEvent(
              new CustomEvent('minpdf-fit-zoom', { detail: { tabId: activeTab.id, fit: 'width' } })
            ),
        },
        {
          id: 'fit-page',
          label: t.view.fitPage,
          keywords: 'fit page zoom vua trang',
          shortcut: 'Ctrl+Shift+2',
          icon: <Maximize2 className="w-4 h-4 text-[var(--accent-secondary)]" />,
          run: () =>
            window.dispatchEvent(
              new CustomEvent('minpdf-fit-zoom', { detail: { tabId: activeTab.id, fit: 'page' } })
            ),
        },
        {
          id: 'rotate-left',
          label: t.view.rotateLeft,
          keywords: 'rotate left xoay trai 90',
          shortcut: 'Ctrl+Shift+L',
          icon: <RotateCcw className="w-4 h-4 text-[#94A3B8]" />,
          run: () => rotateView(activeTab.id, -90),
        },
        {
          id: 'rotate-right',
          label: t.view.rotateRight,
          keywords: 'rotate right xoay phai 90',
          shortcut: 'Ctrl+Shift+R',
          icon: <RotateCw className="w-4 h-4 text-[#94A3B8]" />,
          run: () => rotateView(activeTab.id, 90),
        },
        {
          id: 'print',
          label: t.app.print,
          keywords: 'print in',
          shortcut: 'Ctrl+P',
          icon: <Printer className="w-4 h-4 text-[#94A3B8]" />,
          run: () => printActiveDocument(activeTab),
        }
      );
    }

    items.push({
      id: 'settings',
      label: lang === 'vi' ? 'Cài Đặt Ứng Dụng MinPDF' : 'Application Settings',
      keywords: 'settings preferences cai dat tuy chon autosave session',
      shortcut: 'Ctrl+,',
      icon: <Settings className="w-4 h-4 text-[var(--accent-primary)]" />,
      run: () => setActiveModal('settings'),
    });

    items.push({
      id: 'shortcuts-help',
      label: lang === 'vi' ? 'Bảng Phím Tắt MinPDF Studio' : 'Keyboard Shortcuts Cheat Sheet',
      keywords: 'shortcuts hotkeys keyboard phim tat huong dan help',
      shortcut: 'Ctrl+/',
      icon: <Keyboard className="w-4 h-4 text-[var(--accent-primary)]" />,
      run: () => setActiveModal('shortcuts'),
    });

    items.push({
      id: 'check-updates',
      label: t.updater.checkForUpdates,
      keywords: 'update upgrade version cap nhat phien ban moi github',
      icon: <Download className="w-4 h-4 text-[var(--accent-primary)]" />,
      run: () => checkForUpdates({ silent: false }),
    });

    items.push({
      id: 'lang',
      label: lang === 'vi' ? 'Switch UI Language → English' : 'Chuyển giao diện → Tiếng Việt',
      keywords: 'language ngon ngu vietnamese english',
      icon: <Command className="w-4 h-4 text-[var(--accent-secondary)]" />,
      run: () => setLanguage(lang === 'vi' ? 'en' : 'vi'),
    });

    return items;
  }, [
    activeTab,
    checkForUpdates,
    lang,
    onPasswordPrompt,
    paperTheme,
    rotateView,
    setActiveModal,
    setLanguage,
    setMode,
    setPaperTheme,
    setPresentationMode,
    setRightDock,
    t,
    toggleSplitView,
  ]);

  const pageJumpTarget = useMemo(() => {
    const trimmed = query.trim();
    if (!activeTab || !trimmed.startsWith(':')) return null;
    const num = parseInt(trimmed.slice(1), 10);
    if (Number.isNaN(num)) return null;
    const max = activeTab.edits.pages.filter((p) => !p.deleted).length || activeTab.pageCount;
    return Math.max(1, Math.min(max, num));
  }, [activeTab, query]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q || pageJumpTarget !== null) return commands;
    return commands.filter(
      (c) => c.label.toLowerCase().includes(q) || c.keywords.toLowerCase().includes(q)
    );
  }, [commands, pageJumpTarget, query]);

  if (!isOpen) return null;

  const executeSelected = () => {
    if (pageJumpTarget !== null) {
      onJumpToPage(pageJumpTarget);
      setOpen(false);
      return;
    }
    const target = filtered[selectedIdx];
    if (target) {
      setOpen(false);
      target.run();
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-[var(--surface-backdrop)] backdrop-blur-md flex items-start justify-center pt-24 px-4"
      onClick={() => setOpen(false)}
    >
      <div
        role="dialog"
        aria-modal="true"
        aria-label={t.app.commandPalette}
        className="glass-modal w-full max-w-xl rounded-[24px] overflow-hidden animate-glass-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-3 px-4 py-3.5 border-b border-[var(--border-hairline)]">
          <Command className="w-4 h-4 text-[var(--accent-primary)] shrink-0" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => {
              setQuery(e.target.value);
              setSelectedIdx(0);
            }}
            onKeyDown={(e) => {
              if (e.key === 'Escape') setOpen(false);
              if (e.key === 'ArrowDown') {
                e.preventDefault();
                setSelectedIdx((i) => Math.min(filtered.length - 1, i + 1));
              }
              if (e.key === 'ArrowUp') {
                e.preventDefault();
                setSelectedIdx((i) => Math.max(0, i - 1));
              }
              if (e.key === 'Enter') {
                e.preventDefault();
                executeSelected();
              }
            }}
            placeholder={
              lang === 'vi'
                ? 'Gõ tên lệnh, hoặc :12 để nhảy nhanh tới trang 12...'
                : 'Type a command, or :12 to jump to page 12...'
            }
            className="w-full bg-transparent text-sm text-[var(--chrome-platinum)] placeholder:text-[var(--chrome-muted)] focus:outline-none"
          />
          <kbd className="text-[10px] font-mono px-1.5 py-0.5 rounded-md bg-[var(--surface-subtle)] border border-[var(--border-hairline)] text-[var(--chrome-secondary)]">
            ESC
          </kbd>
        </div>

        <div className="max-h-80 overflow-y-auto p-2 flex flex-col gap-0.5">
          {pageJumpTarget !== null ? (
            <button
              onClick={executeSelected}
              className="flex items-center justify-between px-3.5 py-2.5 rounded-xl bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] text-sm text-[var(--chrome-platinum)]"
            >
              <span>
                {t.app.page} {pageJumpTarget}
              </span>
              <span className="text-xs font-mono text-[var(--accent-primary)]">Enter ↵</span>
            </button>
          ) : filtered.length === 0 ? (
            <div className="py-8 px-4 text-center text-xs text-[var(--chrome-muted)]">
              {lang === 'vi'
                ? `Không tìm thấy lệnh khớp với "${query.trim()}"`
                : `No commands match "${query.trim()}"`}
            </div>
          ) : (
            filtered.map((cmd, idx) => (
              <button
                key={cmd.id}
                onMouseEnter={() => setSelectedIdx(idx)}
                onClick={() => {
                  setOpen(false);
                  cmd.run();
                }}
                className={`flex items-center justify-between px-3 py-2.5 rounded-xl text-[13px] ${
                  idx === selectedIdx
                    ? 'bg-[var(--accent-primary-bg)] text-[var(--chrome-platinum)] border border-[var(--border-accent)]'
                    : 'text-[var(--chrome-secondary)] border border-transparent hover:bg-[var(--surface-hover)] hover:text-[var(--chrome-platinum)]'
                }`}
              >
                <span className="flex items-center gap-3">
                  {cmd.icon}
                  <span>{cmd.label}</span>
                </span>
                {cmd.shortcut && (
                  <kbd className="text-[10.5px] font-mono text-[#94A3B8] bg-white/[0.04] px-2 py-0.5 rounded-md border border-white/[0.08]">
                    {cmd.shortcut}
                  </kbd>
                )}
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
