import React, { useState } from 'react';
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
  const [compressedBytes, setCompressedBytes] = useState<Uint8Array | null>(null);
  const [imgFormat, setImgFormat] = useState<'png' | 'jpeg' | 'webp'>('png');
  const [imgDpi, setImgDpi] = useState<number>(150);
  const [pickedImages, setPickedImages] = useState<File[]>([]);
  const [busy, setBusy] = useState(false);

  if (activeModal !== 'convert') return null;

  const bridge = getPlatformBridge();

  const handleCompress = async () => {
    if (!activeTab) return;
    setBusy(true);
    try {
      const baseBytes = activeTab.isDirty
        ? await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
            password: activeTab.password,
          })
        : activeTab.bytes;
      const result = await bridge.compressPdfNative(baseBytes, preset, activeTab.password);
      setCompressedBytes(result);
      pushToast(t.notifications.compressedDone, 'emerald');
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleExportImages = async () => {
    if (!activeTab) return;
    setBusy(true);
    try {
      const zipBytes = await exportAllPagesAsImagesZip(activeTab, imgFormat, imgDpi);
      await bridge.saveBinaryFile(
        `${activeTab.name.replace(/\.pdf$/i, '')}_${imgDpi}dpi.zip`,
        zipBytes,
        'application/zip'
      );
      pushToast(t.notifications.savedSuccess, 'emerald');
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
      setActiveModal(null);
      pushToast(t.notifications.savedSuccess, 'emerald');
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
      await bridge.saveBinaryFile(
        `${base}.${kind}`,
        new TextEncoder().encode(content),
        mime
      );
      pushToast(t.notifications.savedSuccess, 'emerald');
    } finally {
      setBusy(false);
    }
  };

  const origLen = activeTab?.bytes.byteLength || 0;
  const newLen = compressedBytes?.byteLength || 0;
  const savedPct = origLen > 0 && compressedBytes ? Math.max(0, Math.round((1 - newLen / origLen) * 100)) : 0;

  return (
    <div
      className="fixed inset-0 z-50 bg-[#05070D]/80 backdrop-blur-md flex items-center justify-center p-6"
      onClick={() => setActiveModal(null)}
    >
      <div
        className="glass-modal w-full max-w-2xl rounded-3xl overflow-hidden animate-glass-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-6 py-4 border-b border-white/10 flex items-center justify-between">
          <div className="flex items-center gap-3">
            <Sparkles className="w-5 h-5 text-[#22D3EE]" />
            <h2 className="text-base font-bold text-[#E2E8F0]">{t.convert.title}</h2>
          </div>
          <button
            onClick={() => setActiveModal(null)}
            className="glass-pill-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Sub-tab Pills */}
        <div className="px-6 pt-4 flex flex-wrap items-center gap-1.5">
          <button
            data-active={tab === 'compress'}
            onClick={() => setTab('compress')}
            className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
          >
            <Minimize2 className="w-3.5 h-3.5 text-[#22D3EE]" />
            <span>{t.convert.compressTab}</span>
          </button>
          <button
            data-active={tab === 'pdf2img'}
            onClick={() => setTab('pdf2img')}
            className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
          >
            <FileImage className="w-3.5 h-3.5 text-[#3B82F6]" />
            <span>{t.convert.pdfToImagesTab}</span>
          </button>
          <button
            data-active={tab === 'img2pdf'}
            onClick={() => setTab('img2pdf')}
            className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
          >
            <ImagePlus className="w-3.5 h-3.5 text-emerald-400" />
            <span>{t.convert.imagesToPdfTab}</span>
          </button>
          <button
            data-active={tab === 'exportText'}
            onClick={() => setTab('exportText')}
            className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
          >
            <FileCode2 className="w-3.5 h-3.5 text-amber-300" />
            <span>{t.convert.exportTextTab}</span>
          </button>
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
                      setCompressedBytes(null);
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
                    <div className="text-sm font-mono font-bold text-[#22D3EE]">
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
                        setBusy(true);
                        try {
                          // Reload fresh page descriptors & reset baked edits so overlays are NEVER duplicated!
                          await reloadTabWithNewBytes(activeTab.id, compressedBytes, {
                            resetEdits: true,
                            markClean: false,
                          });
                          setActiveModal(null);
                        } finally {
                          setBusy(false);
                        }
                      }}
                      className="glass-pill-btn px-4 py-2.5 rounded-2xl text-xs border-emerald-400/40 text-emerald-300"
                    >
                      {t.convert.applyCompressed}
                    </button>
                    <button
                      onClick={() =>
                        bridge.savePdfAs(
                          `${activeTab.name.replace(/\.pdf$/i, '')}_compressed.pdf`,
                          compressedBytes
                        )
                      }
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
              <label className="glass-well rounded-2xl p-8 border border-dashed border-[#22D3EE]/40 flex flex-col items-center justify-center cursor-pointer text-center">
                <ImagePlus className="w-7 h-7 text-[#22D3EE] mb-2" />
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
                <FileCode2 className="w-5 h-5 text-[#22D3EE]" />
                <span>{t.convert.exportMdNow}</span>
              </button>
              <button
                disabled={busy}
                onClick={() => handleExportStructured('html')}
                className="glass-pill-btn py-4 rounded-2xl text-xs font-semibold flex-col gap-2"
              >
                <FileCode2 className="w-5 h-5 text-[#3B82F6]" />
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
      </div>
    </div>
  );
};
