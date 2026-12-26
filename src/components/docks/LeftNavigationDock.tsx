import React, { useEffect, useRef, useState } from 'react';
import {
  Bookmark,
  CornerDownRight,
  Download,
  Edit2,
  FileDown,
  FileJson,
  LayoutGrid,
  MessageSquare,
  PanelLeftClose,
  PanelLeftOpen,
  Paperclip,
  Plus,
  RotateCw,
  Trash2,
} from 'lucide-react';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import {
  exportAnnotationsToJson,
  exportAnnotationsToMarkdown,
  getOrLoadPdfProxy,
} from '@/services/pdf/documentActions';
import {
  extractAttachments,
  type PdfAttachmentItem,
} from '@/services/pdf/pdfRenderService';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import type { CustomBookmark, LeftDockTab, PageDescriptor } from '@/types/pdf';

interface LeftNavigationDockProps {
  onJumpToPage: (page: number) => void;
}

const ThumbnailCanvas: React.FC<{
  pdfDoc: PDFDocumentProxy | null;
  pageDesc: PageDescriptor;
}> = ({ pdfDoc, pageDesc }) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    let cancelled = false;
    const render = async () => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      if (!pdfDoc || pageDesc.sourcePageIndex === null) {
        canvas.width = 110;
        canvas.height = 152;
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, 110, 152);
        return;
      }

      try {
        const page = await pdfDoc.getPage(pageDesc.sourcePageIndex);
        if (cancelled) return;
        const baseVp = page.getViewport({
          scale: 1,
          rotation: (((page.rotate + pageDesc.rotationDelta) % 360) + 360) % 360,
        });
        const scale = 128 / Math.max(baseVp.width, 1);
        const vp = page.getViewport({
          scale,
          rotation: (((page.rotate + pageDesc.rotationDelta) % 360) + 360) % 360,
        });
        canvas.width = Math.round(vp.width);
        canvas.height = Math.round(vp.height);
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        await page.render({ canvasContext: ctx, viewport: vp }).promise;
      } catch {
        // Ignore cancelled thumbnail render
      }
    };
    render();
    return () => {
      cancelled = true;
    };
  }, [pdfDoc, pageDesc.sourcePageIndex, pageDesc.rotationDelta]);

  return (
    <canvas ref={canvasRef} className="w-full h-auto rounded-lg bg-white shadow-sm block" />
  );
};

export const LeftNavigationDock: React.FC<LeftNavigationDockProps> = ({ onJumpToPage }) => {
  const { t, lang } = useTranslation();
  const activeTab = useActiveTab();
  const leftDockOpen = useWorkspaceStore((s) => s.leftDockOpen);
  const leftDockTab = useWorkspaceStore((s) => s.leftDockTab);
  const setLeftDock = useWorkspaceStore((s) => s.setLeftDock);
  const mutateActiveEdits = useWorkspaceStore((s) => s.mutateActiveEdits);
  const addBookmark = useWorkspaceStore((s) => s.addBookmark);
  const renameBookmark = useWorkspaceStore((s) => s.renameBookmark);
  const deleteBookmark = useWorkspaceStore((s) => s.deleteBookmark);
  const addAttachmentItem = useWorkspaceStore((s) => s.addAttachmentItem);
  const removeAttachmentItem = useWorkspaceStore((s) => s.removeAttachmentItem);
  const deleteAnnotation = useWorkspaceStore((s) => s.deleteAnnotation);
  const selectAnnotation = useWorkspaceStore((s) => s.selectAnnotation);
  const pushToast = useWorkspaceStore((s) => s.pushToast);

  const [pdfDoc, setPdfDoc] = useState<PDFDocumentProxy | null>(null);
  const [nativeAttachments, setNativeAttachments] = useState<PdfAttachmentItem[]>([]);
  const [newBookmarkTitle, setNewBookmarkTitle] = useState('');
  const [editingBookmarkId, setEditingBookmarkId] = useState<string | null>(null);
  const [editingBookmarkText, setEditingBookmarkText] = useState('');
  const [dragIndex, setDragIndex] = useState<number | null>(null);
  const [annKindFilter, setAnnKindFilter] = useState<string>('all');
  const [annSearch, setAnnSearch] = useState('');

  useEffect(() => {
    if (!activeTab) return;
    let alive = true;
    getOrLoadPdfProxy(activeTab)
      .then(async (doc) => {
        if (!alive) return;
        setPdfDoc(doc);
        const att = await extractAttachments(doc);
        if (alive) setNativeAttachments(att);
      })
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [activeTab?.id, activeTab?.byteVersion]);

  if (!activeTab) return null;

  const visiblePages = activeTab.edits.pages.filter((p) => !p.deleted);
  const removedNames = new Set(activeTab.edits.removedAttachmentNames || []);
  const survivingNativeAttachments = nativeAttachments.filter((a) => !removedNames.has(a.name));
  const addedAttachments = activeTab.edits.addedAttachments || [];
  const totalAttachments = survivingNativeAttachments.length + addedAttachments.length;

  const filteredAnnotations = activeTab.edits.annotations.filter((ann) => {
    if (annKindFilter !== 'all') {
      if (annKindFilter === 'markup') {
        if (!['highlight', 'underline', 'squiggly', 'strikethrough'].includes(ann.kind))
          return false;
      } else if (annKindFilter === 'shape') {
        if (!['rect', 'ellipse', 'line', 'arrow', 'polygon'].includes(ann.kind)) return false;
      } else if (ann.kind !== annKindFilter) {
        return false;
      }
    }
    if (annSearch.trim()) {
      const q = annSearch.trim().toLowerCase();
      return (
        (ann.text || '').toLowerCase().includes(q) ||
        ann.author.toLowerCase().includes(q) ||
        ann.kind.toLowerCase().includes(q)
      );
    }
    return true;
  });

  const dockTabs: Array<{ id: LeftDockTab; label: string; icon: React.ReactNode; badge?: number }> = [
    {
      id: 'thumbnails',
      label: t.docks.thumbnails,
      icon: <LayoutGrid className="w-3.5 h-3.5" />,
      badge: visiblePages.length,
    },
    {
      id: 'bookmarks',
      label: t.docks.bookmarks,
      icon: <Bookmark className="w-3.5 h-3.5" />,
      badge: activeTab.edits.bookmarks.length || undefined,
    },
    {
      id: 'annotations',
      label: t.docks.annotations,
      icon: <MessageSquare className="w-3.5 h-3.5" />,
      badge: activeTab.edits.annotations.length || undefined,
    },
    {
      id: 'attachments',
      label: t.docks.attachments,
      icon: <Paperclip className="w-3.5 h-3.5" />,
      badge: totalAttachments || undefined,
    },
  ];

  const activeDockMeta = dockTabs.find((d) => d.id === leftDockTab);

  const handleReorderPage = (fromVisibleIdx: number, toVisibleIdx: number) => {
    if (fromVisibleIdx === toVisibleIdx) return;
    mutateActiveEdits((edits) => {
      const visible = edits.pages.filter((p) => !p.deleted);
      const fromItem = visible[fromVisibleIdx];
      const toItem = visible[toVisibleIdx];
      if (!fromItem || !toItem) return;
      const realFrom = edits.pages.findIndex((p) => p.uid === fromItem.uid);
      const realTo = edits.pages.findIndex((p) => p.uid === toItem.uid);
      const [moved] = edits.pages.splice(realFrom, 1);
      edits.pages.splice(realTo, 0, moved);
    });
  };

  const renderBookmarkTree = (nodes: CustomBookmark[], depth = 0) =>
    nodes.map((node) => (
      <div key={node.id} style={{ paddingLeft: depth * 12 }}>
        <div className="group flex items-center justify-between gap-1 px-2 py-1.5 rounded-xl hover:bg-white/[0.05] transition text-xs">
          {editingBookmarkId === node.id ? (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                renameBookmark(node.id, editingBookmarkText);
                setEditingBookmarkId(null);
              }}
              className="flex-1 flex items-center gap-1"
            >
              <input
                autoFocus
                value={editingBookmarkText}
                onChange={(e) => setEditingBookmarkText(e.target.value)}
                onBlur={() => {
                  renameBookmark(node.id, editingBookmarkText);
                  setEditingBookmarkId(null);
                }}
                className="obsidian-input flex-1 rounded-lg px-2 py-0.5 text-xs"
              />
            </form>
          ) : (
            <button
              onClick={() => onJumpToPage(node.pageNumber)}
              className="flex items-center gap-1.5 min-w-0 text-left flex-1 text-[#E2E8F0]"
            >
              <Bookmark className="w-3.5 h-3.5 text-[var(--accent-primary)] shrink-0" />
              <span className="truncate">{node.title}</span>
            </button>
          )}
          <span className="text-[10px] font-mono tabular-nums text-[#64748B] shrink-0">
            p.{node.pageNumber}
          </span>
          <div className="opacity-0 group-hover:opacity-100 flex items-center gap-0.5 transition shrink-0">
            <button
              onClick={() => {
                const subTitle =
                  lang === 'vi'
                    ? `Mục con (Trang ${activeTab.currentPage})`
                    : `Sub-item (Page ${activeTab.currentPage})`;
                addBookmark(subTitle, activeTab.currentPage, node.id);
              }}
              title={lang === 'vi' ? 'Thêm mục lục con' : 'Add child bookmark'}
              className="p-1 text-[#94A3B8] hover:text-[var(--accent-primary)] hover:bg-[var(--surface-hover)] rounded-md"
            >
              <CornerDownRight className="w-3 h-3" />
            </button>
            <button
              onClick={() => {
                setEditingBookmarkId(node.id);
                setEditingBookmarkText(node.title);
              }}
              title={lang === 'vi' ? 'Đổi tên' : 'Rename'}
              className="p-1 text-[#94A3B8] hover:text-white hover:bg-white/[0.06] rounded-md"
            >
              <Edit2 className="w-3 h-3" />
            </button>
            <button
              onClick={() => deleteBookmark(node.id)}
              title={t.app.delete}
              className="p-1 text-rose-400 hover:bg-rose-500/15 rounded-md"
            >
              <Trash2 className="w-3 h-3" />
            </button>
          </div>
        </div>
        {node.children.length > 0 && renderBookmarkTree(node.children, depth + 1)}
      </div>
    ));

  const handleExportNotes = async (format: 'md' | 'json') => {
    const content =
      format === 'md' ? exportAnnotationsToMarkdown(activeTab) : exportAnnotationsToJson(activeTab);
    const bytes = new TextEncoder().encode(content);
    await getPlatformBridge().saveBinaryFile(
      `${activeTab.name.replace(/\.pdf$/i, '')}_notes.${format}`,
      bytes,
      format === 'md' ? 'text/markdown' : 'application/json'
    );
    pushToast(t.notifications.savedSuccess, 'emerald');
  };

  const handleAddAttachmentFile = () => {
    const input = document.createElement('input');
    input.type = 'file';
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) return;
      const buf = new Uint8Array(await file.arrayBuffer());
      let binary = '';
      const step = 0x8000;
      for (let i = 0; i < buf.length; i += step) {
        binary += String.fromCharCode(...buf.subarray(i, i + step));
      }
      addAttachmentItem({
        id: crypto.randomUUID(),
        name: file.name,
        mimeType: file.type || 'application/octet-stream',
        bytesBase64: btoa(binary),
        sizeBytes: buf.byteLength,
      });
      pushToast(
        lang === 'vi' ? `Đã đính kèm ${file.name}` : `Attached ${file.name}`,
        'emerald'
      );
    };
    input.click();
  };

  // Collapsed State: Single Minimal Edge Toggle (Zero Horizontal Canvas Loss)
  if (!leftDockOpen) {
    return (
      <div className="absolute left-3 top-2.5 z-30 pointer-events-auto animate-glass-in">
        <button
          onClick={() => setLeftDock(true)}
          title={lang === 'vi' ? 'Mở thanh điều hướng' : 'Open Navigation'}
          aria-label={lang === 'vi' ? 'Mở thanh điều hướng' : 'Open Navigation'}
          className="glass-island w-9 h-9 rounded-xl flex items-center justify-center text-[#94A3B8] hover:text-[#F8FAFC] relative transition"
        >
          <PanelLeftOpen className="w-4 h-4" />
          {activeTab.edits.annotations.length > 0 && (
            <span className="absolute top-1.5 right-1.5 w-1.5 h-1.5 rounded-full bg-[var(--accent-primary)]" />
          )}
        </button>
      </div>
    );
  }

  return (
    <aside className="relative z-30 flex items-stretch pl-3 py-2.5 shrink-0 h-full pointer-events-none">
      {/* Unified Single-Layer Floating Glass Drawer */}
      <div className="glass-island rounded-[22px] w-[256px] h-full flex flex-col overflow-hidden pointer-events-auto animate-glass-in">
        {/* Integrated Segmented Tab Header */}
        <div className="p-2.5 pb-2 border-b border-white/[0.06] space-y-2 shrink-0">
          <div className="flex items-center gap-1.5">
            <div className="glass-segmented rounded-xl flex-1 grid grid-cols-4">
              {dockTabs.map((item) => {
                const isActive = leftDockTab === item.id;
                return (
                  <button
                    key={item.id}
                    data-active={isActive}
                    onClick={() => setLeftDock(true, item.id)}
                    title={item.label}
                    aria-label={item.label}
                    className="glass-ghost-btn relative h-7 rounded-[8px]"
                  >
                    <span className={isActive ? 'text-[var(--accent-primary)]' : 'text-current'}>
                      {item.icon}
                    </span>
                    {item.badge !== undefined && item.badge > 0 && item.id !== 'thumbnails' && (
                      <span className="absolute top-1 right-1 w-1.5 h-1.5 rounded-full bg-[var(--accent-primary)]" />
                    )}
                  </button>
                );
              })}
            </div>
            <button
              onClick={() => setLeftDock(false)}
              title={lang === 'vi' ? 'Thu gọn thanh trái' : 'Collapse Sidebar'}
              className="glass-ghost-btn w-7 h-7 rounded-lg shrink-0"
            >
              <PanelLeftClose className="w-3.5 h-3.5" />
            </button>
          </div>

          {/* Active Section Title + Contextual Actions */}
          <div className="flex items-center justify-between gap-1 px-1">
            <div className="flex items-center gap-1.5 min-w-0">
              <h3 className="text-[11px] font-semibold uppercase tracking-[0.12em] text-[#CBD5E1] truncate">
                {activeDockMeta?.label}
              </h3>
              {activeDockMeta?.badge !== undefined && (
                <span className="px-1.5 py-0.5 rounded-full bg-white/[0.06] text-[10px] font-mono tabular-nums text-[#94A3B8]">
                  {activeDockMeta.badge}
                </span>
              )}
            </div>

            {leftDockTab === 'annotations' && activeTab.edits.annotations.length > 0 && (
              <div className="flex items-center gap-0.5 shrink-0">
                <button
                  onClick={() => handleExportNotes('md')}
                  title={t.docks.exportNotesMd}
                  className="glass-ghost-btn h-6 px-1.5 rounded-md text-[10px]"
                >
                  <FileDown className="w-3 h-3" />
                  <span>MD</span>
                </button>
                <button
                  onClick={() => handleExportNotes('json')}
                  title="Export JSON"
                  className="glass-ghost-btn h-6 px-1.5 rounded-md text-[10px]"
                >
                  <FileJson className="w-3 h-3" />
                  <span>JSON</span>
                </button>
              </div>
            )}

            {leftDockTab === 'attachments' && (
              <button
                onClick={handleAddAttachmentFile}
                title={lang === 'vi' ? 'Thêm tệp đính kèm' : 'Attach File'}
                className="glass-ghost-btn h-6 px-2 rounded-md text-[10px] text-[var(--accent-primary)]"
              >
                <Plus className="w-3 h-3" />
                <span>{lang === 'vi' ? 'Thêm' : 'Add'}</span>
              </button>
            )}
          </div>
        </div>

        {/* Scrollable Drawer Body */}
        <div className="flex-1 overflow-y-auto p-3">
          {leftDockTab === 'thumbnails' && (
            <div className="flex flex-col gap-2.5">
              {visiblePages.map((desc, idx) => {
                const logicalNum = idx + 1;
                const isCurrent = activeTab.currentPage === logicalNum;
                return (
                  <div
                    key={desc.uid}
                    draggable
                    onDragStart={() => setDragIndex(idx)}
                    onDragOver={(e) => e.preventDefault()}
                    onDrop={() => {
                      if (dragIndex !== null) handleReorderPage(dragIndex, idx);
                      setDragIndex(null);
                    }}
                    onClick={() => onJumpToPage(logicalNum)}
                    className={`group relative rounded-2xl p-2 cursor-pointer transition border ${
                      isCurrent
                        ? 'bg-[var(--accent-primary-bg)] border-[var(--border-accent)]'
                        : 'bg-white/[0.02] border-white/[0.05] hover:bg-white/[0.045] hover:border-white/[0.12]'
                    }`}
                  >
                    <ThumbnailCanvas pdfDoc={pdfDoc} pageDesc={desc} />
                    <div className="mt-1.5 flex items-center justify-between px-1">
                      <span
                        className={`text-[11px] font-mono tabular-nums ${
                          isCurrent ? 'text-[var(--accent-primary)] font-semibold' : 'text-[#94A3B8]'
                        }`}
                      >
                        {t.app.page} {logicalNum}
                      </span>
                      <div className="flex items-center gap-0.5 opacity-0 group-hover:opacity-100 transition">
                        <button
                          onClick={(e) => {
                            e.stopPropagation();
                            mutateActiveEdits((edits) => {
                              const target = edits.pages.find((p) => p.uid === desc.uid);
                              if (target) target.rotationDelta = (target.rotationDelta + 90) % 360;
                            });
                          }}
                          className="p-1 rounded-md bg-[var(--surface-subtle)] hover:bg-[var(--accent-primary-bg)] text-[var(--chrome-platinum)]"
                          title={t.view.rotateRight}
                        >
                          <RotateCw className="w-3 h-3" />
                        </button>
                        {visiblePages.length > 1 && (
                          <button
                            onClick={(e) => {
                              e.stopPropagation();
                              mutateActiveEdits((edits) => {
                                const target = edits.pages.find((p) => p.uid === desc.uid);
                                if (target) target.deleted = true;
                              });
                            }}
                            className="p-1 rounded-md bg-white/[0.08] hover:bg-rose-500/25 text-rose-300"
                            title={t.app.delete}
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        )}
                      </div>
                    </div>
                  </div>
                );
              })}
            </div>
          )}

          {leftDockTab === 'bookmarks' && (
            <div className="flex flex-col gap-3">
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  const title =
                    newBookmarkTitle.trim() || `${t.app.page} ${activeTab.currentPage}`;
                  addBookmark(title, activeTab.currentPage);
                  setNewBookmarkTitle('');
                }}
                className="flex items-center gap-1.5"
              >
                <input
                  value={newBookmarkTitle}
                  onChange={(e) => setNewBookmarkTitle(e.target.value)}
                  placeholder={t.docks.bookmarkTitlePlaceholder}
                  className="obsidian-input flex-1 min-w-0 rounded-xl px-2.5 py-1.5 text-xs placeholder:text-[#64748B]"
                />
                <button
                  type="submit"
                  title={t.docks.addBookmark}
                  className="glass-cta-btn w-7 h-7 rounded-xl shrink-0"
                >
                  <Plus className="w-3.5 h-3.5" />
                </button>
              </form>

              {activeTab.edits.bookmarks.length === 0 ? (
                <p className="text-xs text-[#64748B] text-center py-8 leading-relaxed">
                  {t.docks.noBookmarks}
                </p>
              ) : (
                <div className="flex flex-col gap-0.5">
                  {renderBookmarkTree(activeTab.edits.bookmarks)}
                </div>
              )}
            </div>
          )}

          {leftDockTab === 'annotations' && (
            <div className="flex flex-col gap-2">
              {activeTab.edits.annotations.length > 0 && (
                <div className="space-y-2 pb-1">
                  <input
                    value={annSearch}
                    onChange={(e) => setAnnSearch(e.target.value)}
                    placeholder={lang === 'vi' ? 'Lọc chú thích...' : 'Filter annotations...'}
                    className="obsidian-input w-full rounded-xl px-2.5 py-1.5 text-xs placeholder:text-[#64748B]"
                  />
                  <div className="flex flex-wrap gap-1">
                    {(
                      [
                        ['all', lang === 'vi' ? 'Tất cả' : 'All'],
                        ['markup', 'Markup'],
                        ['note', 'Note'],
                        ['ink', 'Ink'],
                        ['shape', 'Shape'],
                        ['stamp', 'Stamp'],
                      ] as const
                    ).map(([k, lbl]) => (
                      <button
                        key={k}
                        data-active={annKindFilter === k}
                        onClick={() => setAnnKindFilter(k)}
                        className="glass-ghost-btn px-2 py-0.5 rounded-lg text-[10px] font-medium"
                      >
                        {lbl}
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {filteredAnnotations.length === 0 ? (
                <p className="text-xs text-[#64748B] text-center py-8">{t.docks.noAnnotations}</p>
              ) : (
                filteredAnnotations.map((ann) => (
                  <div
                    key={ann.id}
                    onClick={() => {
                      selectAnnotation(ann.id);
                      onJumpToPage(ann.pageNumber);
                    }}
                    className="rounded-xl bg-white/[0.025] border border-white/[0.05] hover:bg-white/[0.05] hover:border-white/[0.12] p-2.5 cursor-pointer transition group"
                  >
                    <div className="flex items-center justify-between gap-2 mb-1">
                      <span className="flex items-center gap-1.5 text-[10px] uppercase tracking-wider font-semibold text-[#94A3B8]">
                        <span
                          className="w-2 h-2 rounded-full shrink-0"
                          style={{ backgroundColor: ann.color }}
                        />
                        {ann.kind}
                        {ann.isNativeImported && (
                          <span className="px-1 rounded bg-[var(--accent-primary-bg)] text-[9px] text-[var(--accent-primary)]">
                            PDF
                          </span>
                        )}
                      </span>
                      <div className="flex items-center gap-1">
                        <span className="text-[10px] font-mono tabular-nums text-[#64748B]">
                          p.{ann.pageNumber}
                        </span>
                        {!ann.isNativeImported && (
                          <button
                            onClick={(e) => {
                              e.stopPropagation();
                              deleteAnnotation(ann.id);
                            }}
                            className="opacity-0 group-hover:opacity-100 p-0.5 text-rose-400 hover:bg-rose-500/20 rounded"
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        )}
                      </div>
                    </div>
                    <div className="text-xs text-[#F1F5F9] line-clamp-2">
                      {ann.text || `(${ann.kind})`}
                    </div>
                    <div className="text-[10px] text-[#64748B] mt-0.5">{ann.author}</div>
                  </div>
                ))
              )}
            </div>
          )}

          {leftDockTab === 'attachments' && (
            <div className="flex flex-col gap-2">
              {totalAttachments === 0 ? (
                <p className="text-xs text-[#64748B] text-center py-8">{t.docks.noAttachments}</p>
              ) : (
                <>
                  {survivingNativeAttachments.map((att, idx) => (
                    <div
                      key={`nat_${idx}`}
                      className="rounded-xl bg-white/[0.025] border border-white/[0.06] p-3 flex items-center justify-between gap-2"
                    >
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-[#F1F5F9] truncate">
                          {att.name}
                        </div>
                        <div className="text-[10px] font-mono tabular-nums text-[#64748B]">
                          {(att.content.byteLength / 1024).toFixed(1)} KB
                        </div>
                      </div>
                      <div className="flex items-center gap-0.5 shrink-0">
                        <button
                          onClick={() =>
                            getPlatformBridge().saveBinaryFile(
                              att.name,
                              att.content,
                              'application/octet-stream'
                            )
                          }
                          className="glass-ghost-btn w-7 h-7 rounded-lg"
                        >
                          <Download className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                        </button>
                        <button
                          onClick={() => removeAttachmentItem(att.name, false)}
                          className="glass-ghost-btn w-7 h-7 rounded-lg text-rose-400"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  ))}
                  {addedAttachments.map((att) => (
                    <div
                      key={att.id}
                      className="rounded-xl bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] p-3 flex items-center justify-between gap-2"
                    >
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-[var(--accent-primary)] truncate">
                          {att.name}
                        </div>
                        <div className="text-[10px] font-mono tabular-nums text-[#64748B]">
                          {(att.sizeBytes / 1024).toFixed(1)} KB •{' '}
                          {lang === 'vi' ? 'Mới thêm' : 'Pending save'}
                        </div>
                      </div>
                      <button
                        onClick={() => removeAttachmentItem(att.id, true)}
                        className="glass-ghost-btn w-7 h-7 rounded-lg text-rose-400 shrink-0"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                  ))}
                </>
              )}
            </div>
          )}
        </div>
      </div>
    </aside>
  );
};
