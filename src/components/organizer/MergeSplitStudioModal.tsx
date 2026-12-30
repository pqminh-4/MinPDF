import React, { useEffect, useState } from 'react';
import {
  ArrowDown,
  ArrowUp,
  FileText,
  GitMerge,
  Plus,
  Scissors,
  Trash2,
  X,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import { openPdfSourceAsTab } from '@/services/pdf/documentActions';
import { serializeEditedPdf } from '@/services/pdf/pdfSerializer';
import { GlassModalShell } from '@/components/common/GlassModalShell';

interface MergeQueueItem {
  id: string;
  name: string;
  bytes: Uint8Array;
  password?: string;
}

export const MergeSplitStudioModal: React.FC = () => {
  const { t, lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const tabs = useWorkspaceStore((s) => s.tabs);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const activeTab = useActiveTab();

  const [subTab, setSubTab] = useState<'merge' | 'split'>('merge');
  const [mergeList, setMergeList] = useState<MergeQueueItem[]>([]);
  const [rangeText, setRangeText] = useState('1-2, 3');
  const [splitEveryN, setSplitEveryN] = useState<number>(0);
  const [busy, setBusy] = useState(false);

  // P2-11: Release large PDF buffers in merge queue when modal closes
  useEffect(() => {
    if (activeModal !== 'mergeSplit') {
      setMergeList([]);
    }
  }, [activeModal]);

  if (activeModal !== 'mergeSplit') return null;

  const bridge = getPlatformBridge();

  const handleAddFiles = async () => {
    const sources = await bridge.openPdfDialog(true);
    setMergeList((prev) => [
      ...prev,
      ...sources.map((s) => ({ id: crypto.randomUUID(), name: s.name, bytes: s.bytes })),
    ]);
  };

  const handleAddOpenTab = async (tabId: string) => {
    const found = tabs.find((item) => item.id === tabId);
    if (!found) return;
    setBusy(true);
    try {
      const effectiveBytes = found.isDirty
        ? await serializeEditedPdf(found.bytes, found.edits, { password: found.password })
        : found.bytes;
      setMergeList((prev) => [
        ...prev,
        {
          id: crypto.randomUUID(),
          name: found.name,
          bytes: effectiveBytes,
          password: found.password,
        },
      ]);
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const moveItem = (idx: number, delta: number) => {
    const target = idx + delta;
    if (target < 0 || target >= mergeList.length) return;
    setMergeList((prev) => {
      const copy = [...prev];
      const [moved] = copy.splice(idx, 1);
      copy.splice(target, 0, moved);
      return copy;
    });
  };

  const handleMerge = async () => {
    if (mergeList.length < 2) return;
    setBusy(true);
    try {
      const mergedBytes = await bridge.mergePdfsNative(
        mergeList.map((i) => i.bytes),
        mergeList.map((i) => i.password ?? null)
      );
      await openPdfSourceAsTab({
        name: `Merged_${mergeList.length}_files.pdf`,
        bytes: mergedBytes,
        lastModified: Date.now(),
      });
      setMergeList([]);
      pushToast(t.notifications.mergedDone, 'emerald');
      setActiveModal(null);
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleSplit = async () => {
    if (!activeTab) return;
    setBusy(true);
    try {
      // Bake any unsaved page reorders, deletions, rotations, annotations before splitting!
      const effectiveBytes = activeTab.isDirty
        ? await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
            password: activeTab.password,
          })
        : activeTab.bytes;

      const total = activeTab.edits.pages.filter((p) => !p.deleted).length || activeTab.pageCount;
      const ranges: number[][] = [];

      if (splitEveryN > 0) {
        for (let start = 1; start <= total; start += splitEveryN) {
          const chunk: number[] = [];
          for (let p = start; p < start + splitEveryN && p <= total; p++) chunk.push(p);
          ranges.push(chunk);
        }
      } else {
        for (const seg of rangeText.split(',')) {
          const clean = seg.trim();
          if (!clean) continue;
          if (clean.includes('-')) {
            const [a, b] = clean.split('-').map((n) => parseInt(n.trim(), 10));
            const chunk: number[] = [];
            for (let p = Math.max(1, a); p <= Math.min(total, b); p++) chunk.push(p);
            if (chunk.length > 0) ranges.push(chunk);
          } else {
            const p = parseInt(clean, 10);
            if (p >= 1 && p <= total) ranges.push([p]);
          }
        }
      }

      if (ranges.length === 0) return;
      const parts = await bridge.splitPdfNative(effectiveBytes, ranges, activeTab.password);

      if (parts.length === 1) {
        await openPdfSourceAsTab(
          {
            name: `${activeTab.name.replace(/\.pdf$/i, '')}_part1.pdf`,
            bytes: parts[0],
            lastModified: Date.now(),
          },
          activeTab.password
        );
        pushToast(t.notifications.splitDone, 'emerald');
        setActiveModal(null);
      } else {
        const { default: JSZip } = await import('jszip');
        const zip = new JSZip();
        const base = activeTab.name.replace(/\.pdf$/i, '');
        parts.forEach((buf, idx) => {
          zip.file(`${base}_part_${idx + 1}.pdf`, buf);
        });
        const zipBytes = await zip.generateAsync({ type: 'uint8array' });
        const saved = await bridge.saveBinaryFile(`${base}_split.zip`, zipBytes, 'application/zip');
        if (saved) {
          pushToast(t.notifications.splitDone, 'emerald');
          setActiveModal(null);
        }
      }
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  return (
    <GlassModalShell
      open={activeModal === 'mergeSplit'}
      onClose={() => setActiveModal(null)}
      ariaLabel={t.organizer.mergeSplit}
      maxWidthClass="max-w-2xl"
      containerClassName="rounded-[26px]"
    >
        <div className="px-5 py-3.5 border-b border-white/[0.07] flex items-center justify-between">
          <div className="glass-segmented rounded-xl">
            <button
              data-active={subTab === 'merge'}
              onClick={() => setSubTab('merge')}
              className="glass-ghost-btn h-7 px-3 rounded-lg text-xs font-medium"
            >
              <GitMerge className={`w-3.5 h-3.5 ${subTab === 'merge' ? 'text-[var(--accent-primary)]' : ''}`} />
              <span>{t.organizer.mergeTab}</span>
            </button>
            <button
              data-active={subTab === 'split'}
              onClick={() => setSubTab('split')}
              disabled={!activeTab}
              className="glass-ghost-btn h-7 px-3 rounded-lg text-xs font-medium"
            >
              <Scissors className={`w-3.5 h-3.5 ${subTab === 'split' ? 'text-[var(--accent-primary)]' : ''}`} />
              <span>{t.organizer.splitTab}</span>
            </button>
          </div>
          <button
            onClick={() => setActiveModal(null)}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-6 space-y-4">
          {subTab === 'merge' ? (
            <>
              <div className="flex flex-wrap items-center gap-2">
                <button
                  disabled={busy}
                  onClick={handleAddFiles}
                  className="glass-pill-btn px-3.5 py-2 rounded-xl text-xs font-medium"
                >
                  <Plus className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                  <span>{t.organizer.addPdfFiles}</span>
                </button>
                {tabs.map((item) => (
                  <button
                    key={item.id}
                    disabled={busy}
                    onClick={() => handleAddOpenTab(item.id)}
                    className="glass-pill-btn px-2.5 py-1.5 rounded-xl text-[11px]"
                  >
                    + {item.name}
                  </button>
                ))}
              </div>

              <div className="glass-well rounded-2xl p-3 min-h-[180px] max-h-64 overflow-y-auto space-y-2">
                {mergeList.length === 0 ? (
                  <div className="h-36 flex items-center justify-center text-xs text-[#64748B]">
                    {lang === 'vi'
                      ? `Thêm ít nhất 2 tệp PDF để gộp bằng động cơ ${bridge.isDesktop ? 'Rust lopdf' : 'PDF-Lib'}`
                      : `Add at least 2 PDF files to merge via ${bridge.isDesktop ? 'Rust lopdf' : 'PDF-Lib'}`}
                  </div>
                ) : (
                  mergeList.map((item, idx) => (
                    <div
                      key={item.id}
                      className="flex items-center justify-between px-3 py-2 rounded-xl bg-[var(--surface-card)] border border-[var(--border-hairline)] text-xs"
                    >
                      <span className="flex items-center gap-2 truncate">
                        <span className="font-mono text-[var(--accent-primary)]">{idx + 1}.</span>
                        <FileText className="w-3.5 h-3.5 text-[#94A3B8]" />
                        <span className="text-[#E2E8F0] truncate">{item.name}</span>
                      </span>
                      <div className="flex items-center gap-1 shrink-0">
                        <button
                          onClick={() => moveItem(idx, -1)}
                          className="glass-pill-btn w-6 h-6 rounded-lg"
                        >
                          <ArrowUp className="w-3 h-3" />
                        </button>
                        <button
                          onClick={() => moveItem(idx, 1)}
                          className="glass-pill-btn w-6 h-6 rounded-lg"
                        >
                          <ArrowDown className="w-3 h-3" />
                        </button>
                        <button
                          onClick={() =>
                            setMergeList((prev) => prev.filter((x) => x.id !== item.id))
                          }
                          className="glass-pill-btn w-6 h-6 rounded-lg text-rose-400"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  ))
                )}
              </div>

              <div className="flex justify-end">
                <button
                  disabled={mergeList.length < 2 || busy}
                  onClick={handleMerge}
                  className="glass-cta-btn px-5 py-2.5 rounded-2xl text-xs"
                >
                  <GitMerge className="w-4 h-4" />
                  <span>{busy ? '...' : t.organizer.mergeNow}</span>
                </button>
              </div>
            </>
          ) : (
            activeTab && (
              <div className="space-y-4">
                <div className="glass-well rounded-2xl p-4 space-y-3">
                  <div className="text-xs text-[#94A3B8]">
                    Active PDF: <strong className="text-[#E2E8F0]">{activeTab.name}</strong> (
                    {activeTab.pageCount} {t.app.pages})
                  </div>
                  <div>
                    <label className="text-xs text-[#CBD5E1] block mb-1.5">
                      {t.organizer.splitRangesLabel}
                    </label>
                    <input
                      value={rangeText}
                      onChange={(e) => {
                        setRangeText(e.target.value);
                        setSplitEveryN(0);
                      }}
                      className="obsidian-input w-full rounded-xl px-3 py-2 text-xs font-mono text-[var(--accent-primary)]"
                    />
                  </div>
                  <div>
                    <label className="text-xs text-[#CBD5E1] block mb-1.5">
                      {t.organizer.splitEveryNLabel}
                    </label>
                    <input
                      type="number"
                      min={0}
                      max={activeTab.pageCount}
                      value={splitEveryN}
                      onChange={(e) => setSplitEveryN(Math.max(0, Number(e.target.value) || 0))}
                      className="glass-well w-32 rounded-xl px-3 py-2 text-xs font-mono text-[#E2E8F0] focus:outline-none"
                    />
                  </div>
                </div>
                <div className="flex justify-end">
                  <button
                    disabled={busy}
                    onClick={handleSplit}
                    className="glass-cta-btn px-5 py-2.5 rounded-2xl text-xs"
                  >
                    <Scissors className="w-4 h-4" />
                    <span>{busy ? '...' : t.organizer.splitNow}</span>
                  </button>
                </div>
              </div>
            )
          )}
        </div>
    </GlassModalShell>
  );
};
