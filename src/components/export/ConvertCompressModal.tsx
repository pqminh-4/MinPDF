import React, { useEffect, useState } from 'react';
import {
  FileCode2,
  FileImage,
  ImagePlus,
  Minimize2,
  Sparkles,
  X,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  createPdfFromImageFiles,
  exportAllPagesAsImagesZip,
  getOrLoadPdfProxy,
  openPdfSourceAsTab,
  reloadTabWithNewBytes,
} from '@/services/pdf/documentActions';
import { extractFullDocumentMarkdown } from '@/services/pdf/pdfRenderService';
import { serializeEditedPdf } from '@/services/pdf/pdfSerializer';
import { GlassModalShell } from '@/components/common/GlassModalShell';

function fmtSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export const ConvertCompressModal: React.FC = () => {
  const { t } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const activeTab = useActiveTab();

  const [tab, setTab] = useState<'compress' | 'pdf2img' | 'img2pdf' | 'exportText'>('compress');
  const [preset, setPreset] = useState<'extreme' | 'balanced' | 'lossless'>('balanced');
  const [compressedPayload, setCompressedPayload] = useState<{
    tabId: string;
    byteVersion: number;
    bytes: Uint8Array;
  } | null>(null);
  const [imgFormat, setImgFormat] = useState<'png' | 'jpeg' | 'webp'>('png');
  const [imgDpi, setImgDpi] = useState<number>(150);
  const [pickedImages, setPickedImages] = useState<File[]>([]);
  const [busy, setBusy] = useState(false);

  // P0-05: Never leak compressed bytes across tabs, document reloads, or modal re-opens
  useEffect(() => {
    setCompressedPayload(null);
  }, [activeTab?.id, activeTab?.byteVersion, activeModal]);

  const compressedBytes =
    compressedPayload &&
    activeTab &&
    compressedPayload.tabId === activeTab.id &&
    compressedPayload.byteVersion === activeTab.byteVersion
      ? compressedPayload.bytes
      : null;

  if (activeModal !== 'convert') return null;

  const bridge = getPlatformBridge();

  const handleCompress = async () => {
    if (!activeTab) return;
    const sourceTabId = activeTab.id;
    const sourceByteVersion = activeTab.byteVersion;
    setBusy(true);
    try {
      const baseBytes = activeTab.isDirty
        ? await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
            password: activeTab.password,
          })
        : activeTab.bytes;
      const result = await bridge.compressPdfNative(baseBytes, preset, activeTab.password);
      setCompressedPayload({
        tabId: sourceTabId,
        byteVersion: sourceByteVersion,
        bytes: result,
      });
      pushToast(t.notifications.compressedDone, 'emerald');
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleExportImages = async () => {
    if (!activeTab) return;
    setBusy(true);
    try {
      const zipBytes = await exportAllPagesAsImagesZip(activeTab, imgFormat, imgDpi);
      const saved = await bridge.saveBinaryFile(
        `${activeTab.name.replace(/\.pdf$/i, '')}_${imgDpi}dpi.zip`,
        zipBytes,
        'application/zip'
      );
      if (saved) pushToast(t.notifications.savedSuccess, 'emerald');
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleImagesToPdf = async () => {
    if (pickedImages.length === 0) return;
    setBusy(true);
    try {
      const bytes = await createPdfFromImageFiles(pickedImages);
      await openPdfSourceAsTab({
        name: `Converted_${pickedImages.length}_images.pdf`,
        bytes,
        lastModified: Date.now(),
      });
      setPickedImages([]);
      setActiveModal(null);
      pushToast(t.notifications.savedSuccess, 'emerald');
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleExportStructured = async (kind: 'md' | 'html' | 'txt') => {
    if (!activeTab) return;
    setBusy(true);
    try {
      const doc = await getOrLoadPdfProxy(activeTab);
      const { markdown, plainText, html } = await extractFullDocumentMarkdown(
        doc,
        activeTab.edits.pages
      );
      const base = activeTab.name.replace(/\.pdf$/i, '');
      const content = kind === 'md' ? markdown : kind === 'html' ? html : plainText;
      const mime =
        kind === 'md' ? 'text/markdown' : kind === 'html' ? 'text/html' : 'text/plain';
      const saved = await bridge.saveBinaryFile(
        `${base}.${kind}`,
        new TextEncoder().encode(content),
        mime
      );
      if (saved) pushToast(t.notifications.savedSuccess, 'emerald');
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const origLen = activeTab?.bytes.byteLength || 0;
  const newLen = compressedBytes?.byteLength || 0;
  const savedPct = origLen > 0 && compressedBytes ? Math.max(0, Math.round((1 - newLen / origLen) * 100)) : 0;

  return (
    <GlassModalShell
      open={activeModal === 'convert'}
      onClose={() => setActiveModal(null)}
      ariaLabel={t.convert.title}
      maxWidthClass="max-w-2xl"
      containerClassName="rounded-[26px]"
    >
        <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-white/[0.045] border border-white/[0.09] flex items-center justify-center">
              <Sparkles className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <h2 className="text-sm font-semibold text-[#F8FAFC]">{t.convert.title}</h2>
          </div>
          <button
            onClick={() => setActiveModal(null)}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Sub-tab Segmented Bar */}
        <div className="px-5 pt-4">
          <div className="glass-segmented rounded-xl w-full grid grid-cols-2 sm:grid-cols-4">
            <button
              data-active={tab === 'compress'}
              onClick={() => setTab('compress')}
              className="glass-ghost-btn h-8 px-2.5 rounded-lg text-xs font-medium"
            >
              <Minimize2 className={`w-3.5 h-3.5 ${tab === 'compress' ? 'text-[var(--accent-primary)]' : ''}`} />
              <span className="truncate">{t.convert.compressTab}</span>
            </button>
            <button
              data-active={tab === 'pdf2img'}
              onClick={() => setTab('pdf2img')}
              className="glass-ghost-btn h-8 px-2.5 rounded-lg text-xs font-medium"
            >
              <FileImage className={`w-3.5 h-3.5 ${tab === 'pdf2img' ? 'text-[var(--accent-primary)]' : ''}`} />
              <span className="truncate">{t.convert.pdfToImagesTab}</span>
            </button>
            <button
              data-active={tab === 'img2pdf'}
              onClick={() => setTab('img2pdf')}
              className="glass-ghost-btn h-8 px-2.5 rounded-lg text-xs font-medium"
            >
              <ImagePlus className={`w-3.5 h-3.5 ${tab === 'img2pdf' ? 'text-[var(--accent-primary)]' : ''}`} />
              <span className="truncate">{t.convert.imagesToPdfTab}</span>
            </button>
            <button
              data-active={tab === 'exportText'}
              onClick={() => setTab('exportText')}
              className="glass-ghost-btn h-8 px-2.5 rounded-lg text-xs font-medium"
            >
              <FileCode2 className={`w-3.5 h-3.5 ${tab === 'exportText' ? 'text-[var(--accent-primary)]' : ''}`} />
              <span className="truncate">{t.convert.exportTextTab}</span>
            </button>
          </div>
        </div>

        <div className="p-6 space-y-4">
          {tab === 'compress' && activeTab && (
            <>
              <div className="grid grid-cols-1 gap-2">
                {(
                  [
                    ['extreme', t.convert.presetExtreme],
                    ['balanced', t.convert.presetBalanced],
                    ['lossless', t.convert.presetLossless],
                  ] as const
                ).map(([id, label]) => (
                  <button
                    key={id}
                    data-active={preset === id}
                    onClick={() => {
                      setPreset(id);
                      setCompressedPayload(null);
                    }}
                    className="glass-pill-btn justify-start px-4 py-3 rounded-2xl text-xs font-medium"
                  >
                    {label}
                  </button>
                ))}
              </div>

              {compressedBytes && (
                <div className="glass-well rounded-2xl p-4 grid grid-cols-3 gap-3 text-center">
                  <div>
                    <div className="text-[11px] text-[#94A3B8]">{t.convert.originalSize}</div>
                    <div className="text-sm font-mono font-bold text-[#E2E8F0]">
                      {fmtSize(origLen)}
                    </div>
                  </div>
                  <div>
                    <div className="text-[11px] text-[#94A3B8]">{t.convert.compressedSize}</div>
                    <div className="text-sm font-mono font-bold text-[var(--accent-primary)]">
                      {fmtSize(newLen)}
                    </div>
                  </div>
                  <div>
                    <div className="text-[11px] text-[#94A3B8]">{t.convert.savedPercent}</div>
                    <div className="text-sm font-mono font-bold text-emerald-400">
                      -{savedPct}%
                    </div>
                  </div>
                </div>
              )}

              <div className="flex flex-wrap items-center justify-end gap-2">
                <button
                  disabled={busy}
                  onClick={handleCompress}
                  className="glass-cta-btn px-5 py-2.5 rounded-2xl text-xs"
                >
                  {busy ? '...' : t.convert.compressNow}
                </button>
                {compressedBytes && (
                  <>
                    <button
                      disabled={busy}
                      onClick={async () => {
                        if (
                          !compressedPayload ||
                          compressedPayload.tabId !== activeTab.id ||
                          compressedPayload.byteVersion !== activeTab.byteVersion
                        ) {
                          return;
                        }
                        setBusy(true);
                        try {
                          // Reload fresh page descriptors & reset baked edits so overlays are NEVER duplicated!
                          await reloadTabWithNewBytes(activeTab.id, compressedPayload.bytes, {
                            resetEdits: true,
                            markClean: false,
                          });
                          setCompressedPayload(null);
                          setActiveModal(null);
                        } catch (err) {
                          pushToast(err instanceof Error ? err.message : String(err), 'rose');
                        } finally {
                          setBusy(false);
                        }
                      }}
                      className="glass-pill-btn px-4 py-2.5 rounded-2xl text-xs border-emerald-400/40 text-emerald-300"
                    >
                      {t.convert.applyCompressed}
                    </button>
                    <button
                      onClick={async () => {
                        try {
                          const res = await bridge.savePdfAs(
                            `${activeTab.name.replace(/\.pdf$/i, '')}_compressed.pdf`,
                            compressedBytes
                          );
                          if (res.success) pushToast(t.notifications.savedSuccess, 'emerald');
                          else if (res.error && res.error !== 'cancelled') pushToast(res.error, 'rose');
                        } catch (err) {
                          pushToast(err instanceof Error ? err.message : String(err), 'rose');
                        }
                      }}
                      className="glass-pill-btn px-4 py-2.5 rounded-2xl text-xs"
                    >
                      {t.convert.saveCompressedAs}
                    </button>
                  </>
                )}
              </div>
            </>
          )}

          {tab === 'pdf2img' && activeTab && (
            <div className="space-y-4">
              <div className="grid grid-cols-2 gap-3">
                <div className="glass-well rounded-2xl p-3.5">
                  <label className="text-xs text-[#94A3B8] block mb-2">
                    {t.convert.imageFormat}
                  </label>
                  <div className="grid grid-cols-3 gap-1.5">
                    {(['png', 'jpeg', 'webp'] as const).map((fmt) => (
                      <button
                        key={fmt}
                        data-active={imgFormat === fmt}
                        onClick={() => setImgFormat(fmt)}
                        className="glass-pill-btn py-1.5 rounded-xl text-xs uppercase font-mono"
                      >
                        {fmt}
                      </button>
                    ))}
                  </div>
                </div>
                <div className="glass-well rounded-2xl p-3.5">
                  <label className="text-xs text-[#94A3B8] block mb-2">{t.convert.imageDpi}</label>
                  <div className="grid grid-cols-3 gap-1.5">
                    {[150, 300, 600].map((dpi) => (
                      <button
                        key={dpi}
                        data-active={imgDpi === dpi}
                        onClick={() => setImgDpi(dpi)}
                        className="glass-pill-btn py-1.5 rounded-xl text-xs font-mono"
                      >
                        {dpi}
                      </button>
                    ))}
                  </div>
                </div>
              </div>
              <div className="flex justify-end">
                <button
                  disabled={busy}
                  onClick={handleExportImages}
                  className="glass-cta-btn px-5 py-2.5 rounded-2xl text-xs"
                >
                  {busy ? '...' : t.convert.exportImagesNow}
                </button>
              </div>
            </div>
          )}

          {tab === 'img2pdf' && (
            <div className="space-y-4">
              <label className="glass-well rounded-2xl p-8 border border-dashed border-[var(--border-accent)] flex flex-col items-center justify-center cursor-pointer text-center">
                <ImagePlus className="w-7 h-7 text-[var(--accent-primary)] mb-2" />
                <span className="text-xs font-medium text-[#E2E8F0]">
                  {pickedImages.length > 0
                    ? `${pickedImages.length} images selected`
                    : t.convert.selectImages}
                </span>
                <input
                  type="file"
                  accept="image/png,image/jpeg,image/webp"
                  multiple
                  className="hidden"
                  onChange={(e) => setPickedImages(Array.from(e.target.files || []))}
                />
              </label>
              <div className="flex justify-end">
                <button
                  disabled={busy || pickedImages.length === 0}
                  onClick={handleImagesToPdf}
                  className="glass-cta-btn px-5 py-2.5 rounded-2xl text-xs"
                >
                  {busy ? '...' : t.convert.buildPdfFromImages}
                </button>
              </div>
            </div>
          )}

          {tab === 'exportText' && activeTab && (
            <div className="grid grid-cols-1 sm:grid-cols-3 gap-3">
              <button
                disabled={busy}
                onClick={() => handleExportStructured('md')}
                className="glass-pill-btn py-4 rounded-2xl text-xs font-semibold flex-col gap-2"
              >
                <FileCode2 className="w-5 h-5 text-[var(--accent-primary)]" />
                <span>{t.convert.exportMdNow}</span>
              </button>
              <button
                disabled={busy}
                onClick={() => handleExportStructured('html')}
                className="glass-pill-btn py-4 rounded-2xl text-xs font-semibold flex-col gap-2"
              >
                <FileCode2 className="w-5 h-5 text-[var(--accent-secondary)]" />
                <span>{t.convert.exportHtmlNow}</span>
              </button>
              <button
                disabled={busy}
                onClick={() => handleExportStructured('txt')}
                className="glass-pill-btn py-4 rounded-2xl text-xs font-semibold flex-col gap-2"
              >
                <FileCode2 className="w-5 h-5 text-emerald-400" />
                <span>{t.convert.exportTxtNow}</span>
              </button>
            </div>
          )}
        </div>
    </GlassModalShell>
  );
};
