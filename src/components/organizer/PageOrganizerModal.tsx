import React, { useEffect, useRef, useState } from 'react';
import {
  CopyPlus,
  FileInput,
  FileOutput,
  FilePlus2,
  Layers,
  RotateCcw,
  RotateCw,
  Trash2,
  X,
} from 'lucide-react';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import {
  syncEditsWithPageLayout,
  useActiveTab,
  useWorkspaceStore,
} from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import {
  buildExternalPageDescriptors,
  getOrLoadPdfProxy,
  openPdfSourceAsTab,
} from '@/services/pdf/documentActions';
import { loadPdfDocument } from '@/services/pdf/pdfRenderService';
import { serializeEditedPdf } from '@/services/pdf/pdfSerializer';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import type { DocumentEditsSnapshot, PageDescriptor } from '@/types/pdf';

const GridPagePreview: React.FC<{
  pdfDoc: PDFDocumentProxy | null;
  pageDesc: PageDescriptor;
}> = ({ pdfDoc, pageDesc }) => {
  const canvasRef = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    let cancelled = false;
    let tempDoc: PDFDocumentProxy | null = null;
    const render = async () => {
      const canvas = canvasRef.current;
      if (!canvas) return;
      const ctx = canvas.getContext('2d');
      if (!ctx) return;

      let docToUse = pdfDoc;
      let pageIndex = pageDesc.sourcePageIndex;

      if (pageDesc.externalPdfBase64 && pageDesc.externalSourcePageIndex) {
        try {
          const bin = atob(pageDesc.externalPdfBase64);
          const arr = new Uint8Array(bin.length);
          for (let i = 0; i < bin.length; i++) arr[i] = bin.charCodeAt(i);
          tempDoc = await loadPdfDocument(arr);
          docToUse = tempDoc;
          pageIndex = pageDesc.externalSourcePageIndex;
        } catch {
          docToUse = null;
        }
      }

      if (!docToUse || pageIndex === null) {
        canvas.width = 160;
        canvas.height = 224;
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, 160, 224);
        ctx.fillStyle = '#94A3B8';
        ctx.font = '12px sans-serif';
        ctx.fillText('Blank Page', 48, 114);
        return;
      }

      try {
        const page = await docToUse.getPage(pageIndex);
        if (cancelled) return;
        const rot = (((page.rotate + pageDesc.rotationDelta) % 360) + 360) % 360;
        const base = page.getViewport({ scale: 1, rotation: rot });
        const vp = page.getViewport({ scale: 180 / Math.max(base.width, 1), rotation: rot });
        canvas.width = Math.round(vp.width);
        canvas.height = Math.round(vp.height);
        ctx.fillStyle = '#FFFFFF';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        await page.render({ canvasContext: ctx, viewport: vp }).promise;
      } catch {
        // ignore cancel
      }
    };
    render();
    return () => {
      cancelled = true;
      tempDoc?.destroy().catch(() => {});
    };
  }, [
    pdfDoc,
    pageDesc.sourcePageIndex,
    pageDesc.externalPdfBase64,
    pageDesc.externalSourcePageIndex,
    pageDesc.rotationDelta,
  ]);

  return <canvas ref={canvasRef} className="w-full h-auto rounded-lg bg-white block" />;
};

export const PageOrganizerModal: React.FC = () => {
  const { t, lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const mutateActiveEdits = useWorkspaceStore((s) => s.mutateActiveEdits);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const activeTab = useActiveTab();

  const [pdfDoc, setPdfDoc] = useState<PDFDocumentProxy | null>(null);
  const [selectedUids, setSelectedUids] = useState<Set<string>>(new Set());
  const [lastClickedIdx, setLastClickedIdx] = useState<number | null>(null);
  const [dragIdx, setDragIdx] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    if (activeModal !== 'organizer' || !activeTab) return;
    let alive = true;
    getOrLoadPdfProxy(activeTab)
      .then((doc) => alive && setPdfDoc(doc))
      .catch(() => {});
    return () => {
      alive = false;
    };
  }, [activeModal, activeTab]);

  if (activeModal !== 'organizer' || !activeTab) return null;

  const visiblePages = activeTab.edits.pages.filter((p) => !p.deleted);

  const toggleSelect = (uid: string, idx: number, ctrl: boolean, shift: boolean) => {
    if (shift && lastClickedIdx !== null) {
      const start = Math.min(lastClickedIdx, idx);
      const end = Math.max(lastClickedIdx, idx);
      setSelectedUids((prev) => {
        const next = new Set(ctrl ? prev : []);
        for (let i = start; i <= end; i++) {
          if (visiblePages[i]) next.add(visiblePages[i].uid);
        }
        return next;
      });
      return;
    }

    setLastClickedIdx(idx);
    setSelectedUids((prev) => {
      const next = new Set(ctrl ? prev : []);
      if (next.has(uid)) next.delete(uid);
      else next.add(uid);
      return next;
    });
  };

  const handleRotateSelected = (delta: 90 | -90) => {
    if (selectedUids.size === 0) return;
    mutateActiveEdits((edits) => {
      for (const p of edits.pages) {
        if (selectedUids.has(p.uid)) {
          p.rotationDelta = (((p.rotationDelta + delta) % 360) + 360) % 360;
        }
      }
    });
  };

  const handleDuplicateSelected = () => {
    if (selectedUids.size === 0) return;
    mutateActiveEdits((edits) => {
      const nextPages: PageDescriptor[] = [];
      for (const p of edits.pages) {
        nextPages.push(p);
        if (selectedUids.has(p.uid) && !p.deleted) {
          nextPages.push({ ...p, uid: crypto.randomUUID() });
        }
      }
      edits.pages = nextPages;
    });
  };

  const handleDeleteSelected = () => {
    if (selectedUids.size === 0 || selectedUids.size >= visiblePages.length) return;
    mutateActiveEdits((edits) => {
      for (const p of edits.pages) {
        if (selectedUids.has(p.uid)) p.deleted = true;
      }
    });
    setSelectedUids(new Set());
  };

  const handleInsertBlank = () => {
    mutateActiveEdits((edits) => {
      const blankPage: PageDescriptor = {
        uid: crypto.randomUUID(),
        sourcePageIndex: null,
        rotationDelta: 0,
        widthPt: 595.28,
        heightPt: 841.89,
      };
      // Insert right after the last selected page (or at the end if none selected)
      let insertAfterIdx = -1;
      edits.pages.forEach((p, idx) => {
        if (selectedUids.has(p.uid) && !p.deleted) insertAfterIdx = idx;
      });
      if (insertAfterIdx >= 0) {
        edits.pages.splice(insertAfterIdx + 1, 0, blankPage);
      } else {
        edits.pages.push(blankPage);
      }
    });
  };

  const handleInsertFromPdf = async () => {
    setBusy(true);
    try {
      const files = await getPlatformBridge().openPdfDialog(false);
      if (files.length === 0) return;
      const extPages = await buildExternalPageDescriptors(files[0].bytes);
      if (extPages.length === 0) return;
      mutateActiveEdits((edits) => {
        let insertAfterIdx = -1;
        edits.pages.forEach((p, idx) => {
          if (selectedUids.has(p.uid) && !p.deleted) insertAfterIdx = idx;
        });
        if (insertAfterIdx >= 0) {
          edits.pages.splice(insertAfterIdx + 1, 0, ...extPages);
        } else {
          edits.pages.push(...extPages);
        }
      });
      pushToast(
        lang === 'vi'
          ? `Đã chèn ${extPages.length} trang từ ${files[0].name}`
          : `Inserted ${extPages.length} pages from ${files[0].name}`,
        'emerald'
      );
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleExtractSelected = async () => {
    if (selectedUids.size === 0) return;
    setBusy(true);
    try {
      // Deep clone edits and remap ALL annotations/textEdits/signatures/crops cleanly onto extracted pages!
      const clonedEdits: DocumentEditsSnapshot = JSON.parse(JSON.stringify(activeTab.edits));
      const oldVisibleUids = clonedEdits.pages.filter((p) => !p.deleted).map((p) => p.uid);
      clonedEdits.pages = clonedEdits.pages.map((p) => ({
        ...p,
        deleted: p.deleted || !selectedUids.has(p.uid),
      }));
      syncEditsWithPageLayout(clonedEdits, oldVisibleUids);

      const extractedBytes = await serializeEditedPdf(activeTab.bytes, clonedEdits, {
        password: activeTab.password,
      });
      await openPdfSourceAsTab({
        name: `${activeTab.name.replace(/\.pdf$/i, '')}_extracted.pdf`,
        bytes: extractedBytes,
        lastModified: Date.now(),
      });
      setActiveModal(null);
      pushToast(t.notifications.splitDone, 'emerald');
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleDropReorder = (fromIdx: number, toIdx: number) => {
    if (fromIdx === toIdx) return;
    mutateActiveEdits((edits) => {
      const vis = edits.pages.filter((p) => !p.deleted);
      const fromItem = vis[fromIdx];
      const toItem = vis[toIdx];
      if (!fromItem || !toItem) return;
      const realFrom = edits.pages.findIndex((p) => p.uid === fromItem.uid);
      const realTo = edits.pages.findIndex((p) => p.uid === toItem.uid);
      const [moved] = edits.pages.splice(realFrom, 1);
      edits.pages.splice(realTo, 0, moved);
    });
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-[var(--surface-backdrop)] backdrop-blur-md flex items-center justify-center p-6"
      onClick={() => setActiveModal(null)}
    >
      <div
        className="glass-modal w-full max-w-5xl h-[82vh] rounded-[26px] flex flex-col overflow-hidden animate-glass-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between gap-4">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-white/[0.045] border border-white/[0.09] flex items-center justify-center">
              <Layers className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-[#F8FAFC]">{t.organizer.title}</h2>
              <p className="text-[11px] text-[#94A3B8] mt-0.5">{t.organizer.dragHint}</p>
            </div>
          </div>
          <button
            onClick={() => setActiveModal(null)}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="px-5 py-2.5 border-b border-white/[0.06] flex flex-wrap items-center justify-between gap-2 bg-white/[0.015]">
          <div className="flex flex-wrap items-center gap-2">
            <button onClick={handleInsertBlank} className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs">
              <FilePlus2 className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>{t.organizer.insertBlank}</span>
            </button>
            <button
              onClick={handleInsertFromPdf}
              disabled={busy}
              className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
            >
              <FileInput className="w-3.5 h-3.5 text-emerald-400" />
              <span>{lang === 'vi' ? 'Chèn từ PDF khác' : 'Insert from PDF'}</span>
            </button>
            <button
              onClick={() => handleRotateSelected(-90)}
              disabled={selectedUids.size === 0}
              className="glass-pill-btn px-2.5 py-1.5 rounded-xl text-xs"
              title={t.view.rotateLeft}
            >
              <RotateCcw className="w-3.5 h-3.5 text-[var(--accent-secondary)]" />
            </button>
            <button
              onClick={() => handleRotateSelected(90)}
              disabled={selectedUids.size === 0}
              className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
            >
              <RotateCw className="w-3.5 h-3.5 text-[var(--accent-secondary)]" />
              <span>{t.organizer.rotateSelected}</span>
            </button>
            <button
              onClick={handleDuplicateSelected}
              disabled={selectedUids.size === 0}
              className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
            >
              <CopyPlus className="w-3.5 h-3.5 text-emerald-400" />
              <span>{t.organizer.duplicateSelected}</span>
            </button>
            <button
              onClick={handleExtractSelected}
              disabled={selectedUids.size === 0 || busy}
              className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
            >
              <FileOutput className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>{t.organizer.extractSelected}</span>
            </button>
            <button
              onClick={handleDeleteSelected}
              disabled={selectedUids.size === 0 || selectedUids.size >= visiblePages.length}
              className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs text-rose-300 border-rose-500/30"
            >
              <Trash2 className="w-3.5 h-3.5" />
              <span>{t.organizer.deleteSelected}</span>
            </button>
          </div>
          <span className="text-xs font-mono text-[var(--accent-primary)]">
            {selectedUids.size} / {visiblePages.length} {t.organizer.selectedCount}
          </span>
        </div>

        <div className="flex-1 overflow-y-auto p-6 grid grid-cols-2 sm:grid-cols-3 md:grid-cols-4 lg:grid-cols-5 gap-4 content-start">
          {visiblePages.map((desc, idx) => {
            const isSelected = selectedUids.has(desc.uid);
            return (
              <div
                key={desc.uid}
                draggable
                onDragStart={() => setDragIdx(idx)}
                onDragOver={(e) => e.preventDefault()}
                onDrop={() => {
                  if (dragIdx !== null) handleDropReorder(dragIdx, idx);
                  setDragIdx(null);
                }}
                onClick={(e) => toggleSelect(desc.uid, idx, e.ctrlKey || e.metaKey, e.shiftKey)}
                className={`rounded-2xl p-2.5 cursor-pointer border ${
                  isSelected
                    ? 'bg-[var(--accent-primary-bg)] border-[var(--accent-primary)] scale-[1.01]'
                    : 'bg-[var(--surface-card)] border-[var(--border-hairline)] hover:border-[var(--border-accent)]'
                }`}
              >
                <GridPagePreview pdfDoc={pdfDoc} pageDesc={desc} />
                <div className="mt-2 flex items-center justify-between text-xs px-1">
                  <span className="font-mono text-[var(--chrome-platinum)]">
                    {t.app.page} {idx + 1}
                  </span>
                  {desc.rotationDelta !== 0 && (
                    <span className="text-[10px] font-mono text-[var(--accent-primary)]">
                      {desc.rotationDelta}°
                    </span>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      </div>
    </div>
  );
};
