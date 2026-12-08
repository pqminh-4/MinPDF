import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Columns2,
  Command,
  Download,
  FileSignature,
  FolderOpen,
  GitMerge,
  Highlighter,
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
  Sparkles,
  Sun,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  openPdfSourceAsTab,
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

  useEffect(() => {
    if (isOpen) {
      setQuery('');
      setSelectedIdx(0);
      setTimeout(() => inputRef.current?.focus(), 20);
    }
  }, [isOpen]);

  const commands = useMemo<CommandItem[]>(() => {
    const items: CommandItem[] = [
      {
        id: 'open',
        label: t.app.openPdf,
        keywords: 'open file pdf mo tep',
        shortcut: 'Ctrl+O',
        icon: <FolderOpen className="w-4 h-4 text-[#22D3EE]" />,
        run: async () => {
          const files = await getPlatformBridge().openPdfDialog(true);
          for (const f of files) {
            const res = await openPdfSourceAsTab(f);
            if (!res.ok && res.needsPassword) {
              onPasswordPrompt(f);
            }
          }
        },
      },
      {
        id: 'sample',
        label: t.app.createSample,
        keywords: 'sample demo mau tao',
        icon: <Sparkles className="w-4 h-4 text-[#3B82F6]" />,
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
          icon: <Save className="w-4 h-4 text-[#22D3EE]" />,
          run: () => saveActiveTab(true),
        },
        {
          id: 'search',
          label: t.docks.search,
          keywords: 'search find regex tim kiem',
          shortcut: 'Ctrl+F',
          icon: <Search className="w-4 h-4 text-[#22D3EE]" />,
          run: () => setRightDock(true, 'search'),
        },
        {
          id: 'dark-paper',
          label:
            paperTheme === 'obsidian'
              ? `${t.view.paperTheme}: ${t.view.paperOriginal}`
              : `${t.view.paperTheme}: ${t.view.paperObsidian}`,
          keywords: 'dark mode invert obsidian paper dem toi',
          icon:
            paperTheme === 'obsidian' ? (
              <Sun className="w-4 h-4 text-amber-300" />
            ) : (
              <Moon className="w-4 h-4 text-[#22D3EE]" />
            ),
          run: () => setPaperTheme(paperTheme === 'obsidian' ? 'original' : 'obsidian'),
        },
        {
          id: 'presentation',
          label: t.app.presentation,
          keywords: 'present slideshow trinh chieu slide f5',
          shortcut: 'F5',
          icon: <Play className="w-4 h-4 text-[#22D3EE]" />,
          run: () => setPresentationMode(true),
        },
        {
          id: 'split',
          label: t.app.splitView,
          keywords: 'split compare chia doi so sanh',
          icon: <Columns2 className="w-4 h-4 text-[#3B82F6]" />,
          run: () => toggleSplitView(),
        },
        {
          id: 'annotate',
          label: t.modes.annotate,
          keywords: 'annotate highlight draw ink chu thich ve tay',
          icon: <Highlighter className="w-4 h-4 text-amber-300" />,
          run: () => setMode('annotate'),
        },
        {
          id: 'organizer',
          label: t.organizer.title,
          keywords: 'organize reorder rotate delete trang sap xep',
          icon: <Layers className="w-4 h-4 text-[#22D3EE]" />,
          run: () => setActiveModal('organizer'),
        },
        {
          id: 'merge',
          label: t.organizer.mergeSplit,
          keywords: 'merge split combine gop tach',
          icon: <GitMerge className="w-4 h-4 text-[#3B82F6]" />,
          run: () => setActiveModal('mergeSplit'),
        },
        {
          id: 'signature',
          label: t.signature.title,
          keywords: 'sign signature chu ky dien tu',
          icon: <FileSignature className="w-4 h-4 text-emerald-400" />,
          run: () => setActiveModal('signature'),
        },
        {
          id: 'security',
          label: t.security.title,
          keywords: 'password encrypt redact metadata bao mat khoa',
          icon: <Lock className="w-4 h-4 text-rose-400" />,
          run: () => setActiveModal('security'),
        },
        {
          id: 'ocr',
          label: t.ocr.title,
          keywords: 'ocr scan vietnamese english nhan dien chu',
          icon: <ScanText className="w-4 h-4 text-[#22D3EE]" />,
          run: () => setActiveModal('ocr'),
        },
        {
          id: 'convert',
          label: t.convert.title,
          keywords: 'compress convert export image markdown nen',
          icon: <Sparkles className="w-4 h-4 text-[#22D3EE]" />,
          run: () => setActiveModal('convert'),
        },
        {
          id: 'fit-width',
          label: t.view.fitWidth,
          keywords: 'fit width zoom vua chieu ngang',
          icon: <MoveHorizontal className="w-4 h-4 text-[#22D3EE]" />,
          run: () =>
            window.dispatchEvent(
              new CustomEvent('minpdf-fit-zoom', { detail: { tabId: activeTab.id, fit: 'width' } })
            ),
        },
        {
          id: 'fit-page',
          label: t.view.fitPage,
          keywords: 'fit page zoom vua trang',
          icon: <Maximize2 className="w-4 h-4 text-[#3B82F6]" />,
          run: () =>
            window.dispatchEvent(
              new CustomEvent('minpdf-fit-zoom', { detail: { tabId: activeTab.id, fit: 'page' } })
            ),
        },
        {
          id: 'rotate-left',
          label: t.view.rotateLeft,
          keywords: 'rotate left xoay trai 90',
          icon: <RotateCcw className="w-4 h-4 text-[#94A3B8]" />,
          run: () => rotateView(activeTab.id, -90),
        },
        {
          id: 'rotate-right',
          label: t.view.rotateRight,
          keywords: 'rotate right xoay phai 90',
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
      id: 'check-updates',
      label: t.updater.checkForUpdates,
      keywords: 'update upgrade version cap nhat phien ban moi github',
      icon: <Download className="w-4 h-4 text-[#22D3EE]" />,
      run: () => checkForUpdates({ silent: false }),
    });

    items.push({
      id: 'lang',
      label: lang === 'vi' ? 'Switch UI Language → English' : 'Chuyển giao diện → Tiếng Việt',
      keywords: 'language ngon ngu vietnamese english',
      icon: <Command className="w-4 h-4 text-[#3B82F6]" />,
      run: () => setLanguage(lang === 'vi' ? 'en' : 'vi'),
    });

    return items;
  }, [
    activeTab,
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
      className="fixed inset-0 z-50 bg-[#05070D]/70 backdrop-blur-md flex items-start justify-center pt-24 px-4"
      onClick={() => setOpen(false)}
    >
      <div
        className="glass-modal w-full max-w-xl rounded-3xl overflow-hidden animate-glass-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-3 px-4 py-3.5 border-b border-white/10">
          <Command className="w-4 h-4 text-[#22D3EE]" />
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
            className="w-full bg-transparent text-sm text-[#E2E8F0] placeholder:text-[#64748B] focus:outline-none"
          />
          <kbd className="text-[10px] font-mono px-1.5 py-0.5 rounded-md bg-white/5 border border-white/10 text-[#94A3B8]">
            ESC
          </kbd>
        </div>

        <div className="max-h-80 overflow-y-auto p-2 flex flex-col gap-1">
          {pageJumpTarget !== null ? (
            <button
              onClick={executeSelected}
              className="flex items-center justify-between px-3.5 py-2.5 rounded-2xl bg-[#22D3EE]/16 border border-[#22D3EE]/45 text-sm text-[#E2E8F0]"
            >
              <span>
                {t.app.page} {pageJumpTarget}
              </span>
              <span className="text-xs font-mono text-[#22D3EE]">Enter ↵</span>
            </button>
          ) : (
            filtered.map((cmd, idx) => (
              <button
                key={cmd.id}
                onMouseEnter={() => setSelectedIdx(idx)}
                onClick={() => {
                  setOpen(false);
                  cmd.run();
                }}
                className={`flex items-center justify-between px-3.5 py-2.5 rounded-2xl text-sm transition ${
                  idx === selectedIdx
                    ? 'bg-gradient-to-r from-[#22D3EE]/18 to-[#3B82F6]/16 text-[#E2E8F0] border border-[#22D3EE]/45'
                    : 'text-[#CBD5E1] border border-transparent hover:bg-white/5'
                }`}
              >
                <span className="flex items-center gap-3">
                  {cmd.icon}
                  <span>{cmd.label}</span>
                </span>
                {cmd.shortcut && (
                  <kbd className="text-[11px] font-mono text-[#94A3B8] bg-[#05070D]/60 px-2 py-0.5 rounded-lg border border-white/10">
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
