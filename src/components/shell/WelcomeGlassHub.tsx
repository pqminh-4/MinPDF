import React, { useState } from 'react';
import {
  ArrowUpRight,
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
import { useUpdateStore } from '@/stores/useUpdateStore';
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
  const { t, lang } = useTranslation();
  const bridge = getPlatformBridge();
  const recentFiles = useWorkspaceStore((s) => s.recentFiles);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const currentVersion = useUpdateStore((s) => s.currentVersion);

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
      pushToast(
        lang === 'vi' ? 'Không thể mở tệp từ đường dẫn cũ' : 'Unable to open file from saved path',
        'rose'
      );
    }
  };

  const openAndLaunchModal = async (modal: 'ocr' | 'convert') => {
    const files = await bridge.openPdfDialog(false);
    if (files.length === 0) return;
    const res = await openPdfSourceAsTab(files[0]);
    if (!res.ok && res.needsPassword) {
      onPasswordPrompt(files[0]);
      return;
    }
    if (res.ok) setActiveModal(modal);
  };

  return (
    <div
      className="relative z-10 flex-1 overflow-y-auto px-6 lg:px-10 py-8 flex items-start lg:items-center justify-center"
      onDragOver={(e) => {
        e.preventDefault();
        setIsDragOver(true);
      }}
      onDragLeave={() => setIsDragOver(false)}
      onDrop={handleDrop}
    >
      {/* Subtle Ambient Refraction Halo Behind Studio Canvas */}
      <div
        aria-hidden="true"
        className="pointer-events-none fixed top-1/2 left-1/2 -translate-x-1/2 -translate-y-1/2 w-[820px] h-[460px] rounded-full bg-gradient-to-tr from-[#22D3EE]/[0.05] via-[#3B82F6]/[0.05] to-transparent blur-3xl"
      />

      <div className="relative w-full max-w-[1180px] grid grid-cols-1 lg:grid-cols-12 gap-6 animate-glass-in">
        {/* Left Zone (7/12): Editorial Brand Hero & Optical Drop Portal */}
        <section className="glass-island lg:col-span-7 rounded-[28px] p-8 lg:p-9 flex flex-col justify-between min-h-[500px]">
          <div>
            {/* Quiet Smoked Status Eyebrow */}
            <div className="mb-5">
              <div className="inline-flex items-center gap-2 px-3 py-1 rounded-full bg-white/[0.04] border border-white/[0.08] text-[11px] font-medium text-[#CBD5E1]">
                <span className="w-1.5 h-1.5 rounded-full bg-[#22D3EE] shadow-[0_0_8px_#22D3EE]" />
                <Cpu className="w-3.5 h-3.5 text-[#94A3B8]" />
                <span>{bridge.isDesktop ? t.app.desktopEngine : t.app.webEngine}</span>
                <span className="text-white/20">•</span>
                <span className="font-mono tabular-nums text-[#94A3B8]">v{currentVersion}</span>
              </div>
            </div>

            <MinPdfLogo
              variant="hero"
              size={60}
              subtitle={
                bridge.isDesktop
                  ? 'Rust Native • Liquid Glass Studio'
                  : 'Web / PWA • Liquid Glass Studio'
              }
            />

            <p className="mt-4 text-[13.5px] text-[#94A3B8] leading-relaxed max-w-xl">
              {t.app.dragDropHint}
            </p>
          </div>

          {/* Centerpiece Optical Drop Portal */}
          <div
            onClick={handleOpenDialog}
            data-drag-over={isDragOver}
            className="obsidian-drop-portal my-7 flex-1 min-h-[196px] rounded-[22px] p-7 cursor-pointer flex flex-col items-center justify-center text-center group"
          >
            <div className="w-14 h-14 rounded-2xl bg-white/[0.045] border border-white/[0.10] group-hover:border-[#22D3EE]/45 group-hover:bg-[#22D3EE]/12 flex items-center justify-center mb-4 transition-all duration-300 shadow-[inset_0_1px_0_rgba(255,255,255,0.14)]">
              <UploadCloud className="w-6 h-6 text-[#CBD5E1] group-hover:text-[#22D3EE] group-hover:-translate-y-0.5 transition-all duration-200" />
            </div>
            <div className="text-[15px] font-semibold text-[#F8FAFC] tracking-tight">
              {isDragOver
                ? lang === 'vi'
                  ? 'Thả tệp PDF để mở ngay'
                  : 'Release to open PDF files'
                : t.app.openPdf}
            </div>
            <div className="text-xs text-[#64748B] mt-1.5">
              {lang === 'vi'
                ? 'Hỗ trợ PDF 1.0 – 2.0 • Kéo thả nhiều tệp • Xử lý ngoại tuyến 100%'
                : 'PDF 1.0 – 2.0 • Multi-file Drag & Drop • 100% Local Processing'}
            </div>

            <div className="flex flex-wrap items-center justify-center gap-2 mt-4">
              <span className="px-2 py-0.5 rounded-md bg-white/[0.04] border border-white/[0.07] text-[10px] font-mono text-[#94A3B8]">
                Ctrl+O
              </span>
              <span className="px-2 py-0.5 rounded-md bg-white/[0.04] border border-white/[0.07] text-[10px] font-mono text-[#94A3B8]">
                Ctrl+K
              </span>
              <span className="px-2 py-0.5 rounded-md bg-white/[0.04] border border-white/[0.07] text-[10px] font-mono text-[#94A3B8]">
                F5 {t.app.presentation}
              </span>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  setActiveModal('shortcuts');
                }}
                className="px-2 py-0.5 rounded-md bg-white/[0.04] hover:bg-[#22D3EE]/12 border border-white/[0.08] hover:border-[#22D3EE]/35 text-[10px] font-mono text-[#CBD5E1] hover:text-[#22D3EE] transition"
              >
                ? {lang === 'vi' ? 'Phím tắt' : 'Shortcuts'}
              </button>
            </div>
          </div>

          {/* Primary & Secondary Action Bar */}
          <div className="flex flex-wrap items-center justify-between gap-3">
            <div className="flex flex-wrap items-center gap-2.5">
              <button
                onClick={handleOpenDialog}
                className="glass-cta-btn h-10 px-5 rounded-xl text-[13px]"
              >
                <FolderOpen className="w-4 h-4" />
                <span>{t.app.openPdf}</span>
              </button>

              <button
                onClick={handleCreateSample}
                disabled={busySample}
                className="glass-pill-btn h-10 px-4 rounded-xl text-[13px] font-medium"
              >
                <Sparkles className="w-4 h-4 text-[#22D3EE]" />
                <span>{t.app.createSample}</span>
              </button>
            </div>

            <div className="hidden sm:inline-flex items-center gap-1.5 text-[11px] text-[#64748B]">
              <ShieldCheck className="w-3.5 h-3.5 text-[#94A3B8]" />
              <span>{lang === 'vi' ? 'Bảo mật nội bộ' : 'Private & Offline'}</span>
            </div>
          </div>
        </section>

        {/* Right Zone (5/12): Studio Bento (Quick Tools + Recent Documents) */}
        <div className="lg:col-span-5 flex flex-col gap-5">
          {/* Quick Studio Actions */}
          <section className="glass-island rounded-[24px] p-6">
            <div className="flex items-center justify-between mb-4">
              <h2 className="text-[11px] font-semibold uppercase tracking-[0.14em] text-[#94A3B8]">
                {t.app.quickActions}
              </h2>
              <span className="text-[10px] font-mono text-[#64748B]">4 TOOLS</span>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <button
                onClick={() => setActiveModal('mergeSplit')}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-white/[0.04] border border-white/[0.08] group-hover:border-[#22D3EE]/40 group-hover:bg-[#22D3EE]/12 flex items-center justify-center mb-3 transition">
                  <GitMerge className="w-4 h-4 text-[#CBD5E1] group-hover:text-[#22D3EE] transition" />
                </div>
                <div className="text-[12.5px] font-semibold text-[#F1F5F9] leading-snug">
                  {t.app.mergeAction}
                </div>
                <div className="text-[11px] text-[#64748B] mt-0.5">Rust lopdf</div>
              </button>

              <button
                onClick={handleImagesToPdf}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-white/[0.04] border border-white/[0.08] group-hover:border-[#3B82F6]/45 group-hover:bg-[#3B82F6]/12 flex items-center justify-center mb-3 transition">
                  <ImagePlus className="w-4 h-4 text-[#CBD5E1] group-hover:text-[#3B82F6] transition" />
                </div>
                <div className="text-[12.5px] font-semibold text-[#F1F5F9] leading-snug">
                  {t.app.imagesToPdfAction}
                </div>
                <div className="text-[11px] text-[#64748B] mt-0.5">PNG / JPG / WebP</div>
              </button>

              <button
                onClick={() => openAndLaunchModal('ocr')}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-white/[0.04] border border-white/[0.08] group-hover:border-emerald-400/40 group-hover:bg-emerald-500/12 flex items-center justify-center mb-3 transition">
                  <ScanText className="w-4 h-4 text-[#CBD5E1] group-hover:text-emerald-400 transition" />
                </div>
                <div className="text-[12.5px] font-semibold text-[#F1F5F9] leading-snug">
                  {t.app.ocrAction}
                </div>
                <div className="text-[11px] text-[#64748B] mt-0.5">vie + eng offline</div>
              </button>

              <button
                onClick={() => openAndLaunchModal('convert')}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-white/[0.04] border border-white/[0.08] group-hover:border-amber-400/40 group-hover:bg-amber-500/12 flex items-center justify-center mb-3 transition">
                  <Minimize2 className="w-4 h-4 text-[#CBD5E1] group-hover:text-amber-300 transition" />
                </div>
                <div className="text-[12.5px] font-semibold text-[#F1F5F9] leading-snug">
                  {t.app.compressAction}
                </div>
                <div className="text-[11px] text-[#64748B] mt-0.5">Flate + Image</div>
              </button>
            </div>
          </section>

          {/* Recent Documents Studio List */}
          <section className="glass-island rounded-[24px] p-6 flex-1 flex flex-col min-h-[210px]">
            <div className="flex items-center justify-between mb-3.5">
              <div className="flex items-center gap-2">
                <h2 className="text-[11px] font-semibold uppercase tracking-[0.14em] text-[#94A3B8]">
                  {t.app.recentFiles}
                </h2>
                {recentFiles.length > 0 && (
                  <span className="px-1.5 py-0.5 rounded-full bg-white/[0.06] text-[10px] font-mono tabular-nums text-[#CBD5E1]">
                    {recentFiles.length}
                  </span>
                )}
              </div>
              <Clock className="w-3.5 h-3.5 text-[#64748B]" />
            </div>

            {recentFiles.length === 0 ? (
              <div className="flex-1 flex flex-col items-center justify-center text-center py-6 px-4 rounded-2xl bg-white/[0.015] border border-white/[0.04]">
                <div className="w-10 h-10 rounded-full bg-white/[0.04] border border-white/[0.07] flex items-center justify-center mb-2.5">
                  <FileText className="w-4 h-4 text-[#64748B]" />
                </div>
                <span className="text-xs font-medium text-[#94A3B8]">{t.app.noRecentFiles}</span>
                <span className="text-[11px] text-[#64748B] mt-1">
                  {lang === 'vi'
                    ? 'Tệp bạn mở gần đây sẽ xuất hiện tại đây.'
                    : 'Documents you open will appear here.'}
                </span>
              </div>
            ) : (
              <div className="flex flex-col gap-1 overflow-y-auto max-h-52 -mx-1 px-1">
                {recentFiles.slice(0, 6).map((rf) => (
                  <button
                    key={rf.id}
                    onClick={() => handleOpenRecent(rf.filePath)}
                    className="group flex items-center justify-between gap-3 px-3 py-2.5 rounded-xl bg-transparent hover:bg-white/[0.05] border border-transparent hover:border-white/[0.08] transition text-left"
                  >
                    <div className="flex items-center gap-3 min-w-0">
                      <div className="w-8 h-8 rounded-lg bg-white/[0.04] border border-white/[0.07] group-hover:border-[#22D3EE]/35 flex items-center justify-center shrink-0 transition">
                        <FileText className="w-3.5 h-3.5 text-[#94A3B8] group-hover:text-[#22D3EE] transition" />
                      </div>
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-[#F1F5F9] truncate">{rf.name}</div>
                        <div className="text-[11px] text-[#64748B] font-mono tabular-nums mt-0.5">
                          {rf.pageCount} {t.app.pages} • {formatBytes(rf.sizeBytes)}
                        </div>
                      </div>
                    </div>
                    <ArrowUpRight className="w-3.5 h-3.5 text-[#64748B] opacity-0 group-hover:opacity-100 group-hover:text-[#22D3EE] transition shrink-0" />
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
