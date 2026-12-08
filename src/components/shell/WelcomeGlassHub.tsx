import React, { useState } from 'react';
import {
  Clock,
  Cpu,
  FileText,
  FolderOpen,
  GitMerge,
  ImagePlus,
  Minimize2,
  ScanText,
  ShieldCheck,
  Sparkles,
  UploadCloud,
} from 'lucide-react';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  createPdfFromImageFiles,
  openPdfSourceAsTab,
  openSampleDocument,
} from '@/services/pdf/documentActions';
import { MinPdfLogo } from '@/components/brand/MinPdfLogo';

interface WelcomeGlassHubProps {
  onPasswordPrompt: (source: {
    name: string;
    bytes: Uint8Array;
    filePath?: string;
    fileHandle?: FileSystemFileHandle;
  }) => void;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export const WelcomeGlassHub: React.FC<WelcomeGlassHubProps> = ({ onPasswordPrompt }) => {
  const { t } = useTranslation();
  const bridge = getPlatformBridge();
  const recentFiles = useWorkspaceStore((s) => s.recentFiles);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const pushToast = useWorkspaceStore((s) => s.pushToast);

  const [isDragOver, setIsDragOver] = useState(false);
  const [busySample, setBusySample] = useState(false);

  const handleOpenDialog = async () => {
    const sources = await bridge.openPdfDialog(true);
    for (const src of sources) {
      const res = await openPdfSourceAsTab(src);
      if (!res.ok && res.needsPassword) {
        onPasswordPrompt(src);
      }
    }
  };

  const handleCreateSample = async () => {
    setBusySample(true);
    try {
      await openSampleDocument();
    } finally {
      setBusySample(false);
    }
  };

  const handleImagesToPdf = () => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/png,image/jpeg,image/webp';
    input.multiple = true;
    input.onchange = async () => {
      const files = Array.from(input.files || []);
      if (files.length === 0) return;
      const bytes = await createPdfFromImageFiles(files);
      await openPdfSourceAsTab({
        name: `Images_Combined_${files.length}p.pdf`,
        bytes,
        lastModified: Date.now(),
      });
    };
    input.click();
  };

  const handleDrop = async (e: React.DragEvent) => {
    e.preventDefault();
    setIsDragOver(false);
    const files = Array.from(e.dataTransfer.files);
    const pdfs = files.filter((f) => f.name.toLowerCase().endsWith('.pdf'));
    for (const file of pdfs) {
      const bytes = new Uint8Array(await file.arrayBuffer());
      const res = await openPdfSourceAsTab({
        name: file.name,
        bytes,
        lastModified: file.lastModified,
      });
      if (!res.ok && res.needsPassword) {
        onPasswordPrompt({ name: file.name, bytes });
      }
    }
  };

  const handleOpenRecent = async (filePath?: string) => {
    if (!filePath || !bridge.isDesktop) {
      pushToast(t.app.openPdf, 'cyan');
      await handleOpenDialog();
      return;
    }
    try {
      const src = await bridge.readPdfFromPath(filePath);
      const res = await openPdfSourceAsTab(src);
      if (!res.ok && res.needsPassword) onPasswordPrompt(src);
    } catch {
      pushToast('Không thể mở tệp từ đường dẫn cũ', 'rose');
    }
  };

  return (
    <div
      className="relative z-10 flex-1 overflow-y-auto px-6 py-6 flex items-start lg:items-center justify-center"
      onDragOver={(e) => {
        e.preventDefault();
        setIsDragOver(true);
      }}
      onDragLeave={() => setIsDragOver(false)}
      onDrop={handleDrop}
    >
      <div className="w-full max-w-5xl grid grid-cols-1 lg:grid-cols-12 gap-5 animate-glass-in">
        {/* Main Hero Refractive Drop Card */}
        <section
          className={`glass-island lg:col-span-7 rounded-[28px] p-8 flex flex-col justify-between min-h-[430px] transition-all ${
            isDragOver ? 'ring-2 ring-[#22D3EE] scale-[1.01]' : ''
          }`}
        >
          <div>
            <div className="inline-flex items-center gap-2 px-3 py-1 rounded-full bg-[#22D3EE]/12 border border-[#22D3EE]/35 text-[11px] font-medium text-[#22D3EE] mb-5">
              <Cpu className="w-3.5 h-3.5" />
              <span>{bridge.isDesktop ? t.app.desktopEngine : t.app.webEngine}</span>
              <span className="text-white/25">•</span>
              <span className="text-[#E2E8F0]">Liquid Glass Obsidian</span>
            </div>

            <MinPdfLogo
              variant="hero"
              size={58}
              subtitle={bridge.isDesktop ? 'Rust Native • Liquid Glass Obsidian' : 'Web / PWA • Liquid Glass Obsidian'}
            />
            <p className="mt-4 text-sm text-[#94A3B8] leading-relaxed max-w-lg">
              {t.app.dragDropHint}
            </p>
          </div>

          {/* Interactive Specular Drop Zone */}
          <div
            onClick={handleOpenDialog}
            className="glass-well my-6 rounded-2xl p-6 border border-dashed border-[#22D3EE]/30 hover:border-[#22D3EE]/70 transition cursor-pointer flex flex-col items-center justify-center text-center group"
          >
            <div className="w-12 h-12 rounded-2xl bg-gradient-to-br from-[#22D3EE]/22 to-[#3B82F6]/22 border border-[#22D3EE]/45 flex items-center justify-center mb-3 group-hover:scale-105 transition shadow-[0_0_24px_rgba(34,211,238,0.28)]">
              <UploadCloud className="w-6 h-6 text-[#22D3EE]" />
            </div>
            <div className="text-sm font-semibold text-[#E2E8F0]">{t.app.openPdf}</div>
            <div className="text-xs text-[#64748B] mt-1">PDF 1.0 – 2.0 • Ctrl+O • Drag & Drop</div>
          </div>

          <div className="flex flex-wrap items-center gap-3">
            <button
              onClick={handleOpenDialog}
              className="glass-cta-btn px-5 py-2.5 rounded-2xl text-sm"
            >
              <FolderOpen className="w-4 h-4" />
              <span>{t.app.openPdf}</span>
            </button>

            <button
              onClick={handleCreateSample}
              disabled={busySample}
              className="glass-pill-btn px-4 py-2.5 rounded-2xl text-sm font-medium border-[#22D3EE]/35"
            >
              <Sparkles className="w-4 h-4 text-[#22D3EE]" />
              <span>{t.app.createSample}</span>
            </button>
          </div>
        </section>

        {/* Right Column: Quick Tools + Recent Documents */}
        <div className="lg:col-span-5 flex flex-col gap-5">
          {/* Quick Actions Glass Island */}
          <section className="glass-island rounded-[24px] p-5">
            <div className="flex items-center justify-between mb-3.5">
              <h2 className="text-xs font-semibold uppercase tracking-[0.14em] text-[#94A3B8]">
                {t.app.quickActions}
              </h2>
              <ShieldCheck className="w-4 h-4 text-[#22D3EE]" />
            </div>
            <div className="grid grid-cols-2 gap-2.5">
              <button
                onClick={() => setActiveModal('mergeSplit')}
                className="glass-well rounded-2xl p-3.5 text-left hover:bg-[#22D3EE]/10 transition group"
              >
                <GitMerge className="w-4 h-4 text-[#22D3EE] mb-2 group-hover:scale-110 transition" />
                <div className="text-xs font-semibold text-[#E2E8F0]">{t.app.mergeAction}</div>
                <div className="text-[11px] text-[#64748B] mt-0.5">Rust lopdf</div>
              </button>

              <button
                onClick={handleImagesToPdf}
                className="glass-well rounded-2xl p-3.5 text-left hover:bg-[#3B82F6]/10 transition group"
              >
                <ImagePlus className="w-4 h-4 text-[#3B82F6] mb-2 group-hover:scale-110 transition" />
                <div className="text-xs font-semibold text-[#E2E8F0]">
                  {t.app.imagesToPdfAction}
                </div>
                <div className="text-[11px] text-[#64748B] mt-0.5">PNG / JPG / WebP</div>
              </button>

              <button
                onClick={async () => {
                  const files = await bridge.openPdfDialog(false);
                  if (files.length === 0) return;
                  const res = await openPdfSourceAsTab(files[0]);
                  if (!res.ok && res.needsPassword) {
                    onPasswordPrompt(files[0]);
                    return;
                  }
                  if (res.ok) setActiveModal('ocr');
                }}
                className="glass-well rounded-2xl p-3.5 text-left hover:bg-emerald-500/10 transition group"
              >
                <ScanText className="w-4 h-4 text-emerald-400 mb-2 group-hover:scale-110 transition" />
                <div className="text-xs font-semibold text-[#E2E8F0]">{t.app.ocrAction}</div>
                <div className="text-[11px] text-[#64748B] mt-0.5">vie + eng offline</div>
              </button>

              <button
                onClick={async () => {
                  const files = await bridge.openPdfDialog(false);
                  if (files.length === 0) return;
                  const res = await openPdfSourceAsTab(files[0]);
                  if (!res.ok && res.needsPassword) {
                    onPasswordPrompt(files[0]);
                    return;
                  }
                  if (res.ok) setActiveModal('convert');
                }}
                className="glass-well rounded-2xl p-3.5 text-left hover:bg-amber-500/10 transition group"
              >
                <Minimize2 className="w-4 h-4 text-amber-300 mb-2 group-hover:scale-110 transition" />
                <div className="text-xs font-semibold text-[#E2E8F0]">
                  {t.app.compressAction}
                </div>
                <div className="text-[11px] text-[#64748B] mt-0.5">Flate + Image</div>
              </button>
            </div>
          </section>

          {/* Recent Documents Glass Island */}
          <section className="glass-island rounded-[24px] p-5 flex-1 flex flex-col">
            <div className="flex items-center justify-between mb-3">
              <h2 className="text-xs font-semibold uppercase tracking-[0.14em] text-[#94A3B8]">
                {t.app.recentFiles}
              </h2>
              <Clock className="w-3.5 h-3.5 text-[#64748B]" />
            </div>

            {recentFiles.length === 0 ? (
              <div className="flex-1 flex flex-col items-center justify-center text-center py-6 text-xs text-[#64748B]">
                <FileText className="w-7 h-7 mb-2 opacity-40" />
                <span>{t.app.noRecentFiles}</span>
              </div>
            ) : (
              <div className="flex flex-col gap-1.5 overflow-y-auto max-h-48">
                {recentFiles.slice(0, 6).map((rf) => (
                  <button
                    key={rf.id}
                    onClick={() => handleOpenRecent(rf.filePath)}
                    className="flex items-center justify-between px-3 py-2 rounded-xl bg-[#05070D]/45 hover:bg-[#22D3EE]/10 border border-white/5 hover:border-[#22D3EE]/30 transition text-left"
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <FileText className="w-4 h-4 text-[#22D3EE] shrink-0" />
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-[#E2E8F0] truncate">
                          {rf.name}
                        </div>
                        <div className="text-[10px] text-[#64748B]">
                          {rf.pageCount} {t.app.pages} • {formatBytes(rf.sizeBytes)}
                        </div>
                      </div>
                    </div>
                  </button>
                ))}
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
};
