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
  Trash2,
  UploadCloud,
  X,
} from 'lucide-react';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  createPdfFromImageFiles,
  openPdfWithFeedback,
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
  const removeRecentFile = useWorkspaceStore((s) => s.removeRecentFile);
  const clearRecentFiles = useWorkspaceStore((s) => s.clearRecentFiles);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const currentVersion = useUpdateStore((s) => s.currentVersion);

  const [isDragOver, setIsDragOver] = useState(false);
  const [busySample, setBusySample] = useState(false);

  const handleOpenDialog = async () => {
    const sources = await bridge.openPdfDialog(true);
    for (const src of sources) {
      await openPdfWithFeedback(src, onPasswordPrompt);
    }
  };

  const handleCreateSample = async () => {
    setBusySample(true);
    try {
      await openSampleDocument();
    } catch (err) {
      pushToast(String(err), 'rose');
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
      try {
        const bytes = await createPdfFromImageFiles(files);
        await openPdfWithFeedback(
          {
            name: `Images_Combined_${files.length}p.pdf`,
            bytes,
            lastModified: Date.now(),
          },
          onPasswordPrompt
        );
      } catch (err) {
        pushToast(
          `${lang === 'vi' ? 'Không thể tạo PDF từ ảnh' : 'Failed to build PDF from images'}: ${err instanceof Error ? err.message : String(err)}`,
          'rose'
        );
      }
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
      await openPdfWithFeedback(
        {
          name: file.name,
          bytes,
          lastModified: file.lastModified,
        },
        onPasswordPrompt
      );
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
      await openPdfWithFeedback(src, onPasswordPrompt);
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
    const ok = await openPdfWithFeedback(files[0], onPasswordPrompt);
    if (ok) setActiveModal(modal);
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
      <div className="relative w-full max-w-[1160px] grid grid-cols-1 lg:grid-cols-12 gap-6 animate-glass-in">
        {/* Left Zone (7/12): Editorial Desk Hero & Document Drop Portal */}
        <section className="glass-island lg:col-span-7 rounded-[24px] p-7 lg:p-8 flex flex-col justify-between min-h-[490px]">
          <div>
            {/* Editorial Engine Badge */}
            <div className="mb-5">
              <div className="inline-flex items-center gap-2 px-3 py-1 rounded-full bg-[var(--surface-subtle)] border border-[var(--border-hairline)] text-[11px] font-medium text-[var(--chrome-secondary)]">
                <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-primary)]" />
                <Cpu className="w-3.5 h-3.5 text-[var(--accent-primary-soft)]" />
                <span>{bridge.isDesktop ? t.app.desktopEngine : t.app.webEngine}</span>
                <span className="opacity-35">•</span>
                <span className="font-mono tabular-nums text-[var(--chrome-muted)]">
                  v{currentVersion}
                </span>
              </div>
            </div>

            <MinPdfLogo
              variant="hero"
              size={56}
              subtitle={
                bridge.isDesktop
                  ? 'Rust minpdf-core • Editorial PDF Studio'
                  : 'Web / PWA • Editorial PDF Studio'
              }
            />

            <p className="mt-4 text-[13.5px] text-[var(--chrome-secondary)] leading-relaxed max-w-xl">
              {t.app.dragDropHint}
            </p>
          </div>

          {/* Centerpiece Tactile Drop Portal */}
          <div
            onClick={handleOpenDialog}
            data-drag-over={isDragOver}
            className="obsidian-drop-portal my-6 flex-1 min-h-[190px] rounded-[20px] p-6 cursor-pointer flex flex-col items-center justify-center text-center group"
          >
            <div className="w-13 h-13 rounded-2xl bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] flex items-center justify-center mb-3.5">
              <UploadCloud className="w-6 h-6 text-[var(--accent-primary-soft)] group-hover:-translate-y-0.5 transition-transform duration-200" />
            </div>
            <div className="text-[15px] font-semibold text-[var(--chrome-platinum)] tracking-tight">
              {isDragOver
                ? lang === 'vi'
                  ? 'Thả tệp PDF để mở ngay'
                  : 'Release to open PDF files'
                : t.app.openPdf}
            </div>
            <div className="text-xs text-[var(--chrome-muted)] mt-1.5">
              {lang === 'vi'
                ? 'Hỗ trợ PDF 1.0 – 2.0 • AES-256 & PAdES • Xử lý ngoại tuyến 100%'
                : 'PDF 1.0 – 2.0 • AES-256 & PAdES • 100% Local Processing'}
            </div>

            <div className="flex flex-wrap items-center justify-center gap-2 mt-4">
              <span className="px-2 py-0.5 rounded-md bg-[var(--surface-subtle)] border border-[var(--border-hairline)] text-[10px] font-mono text-[var(--chrome-secondary)]">
                Ctrl+O
              </span>
              <span className="px-2 py-0.5 rounded-md bg-[var(--surface-subtle)] border border-[var(--border-hairline)] text-[10px] font-mono text-[var(--chrome-secondary)]">
                Ctrl+K
              </span>
              <span className="px-2 py-0.5 rounded-md bg-[var(--surface-subtle)] border border-[var(--border-hairline)] text-[10px] font-mono text-[var(--chrome-secondary)]">
                F5 {t.app.presentation}
              </span>
              <button
                type="button"
                onClick={(e) => {
                  e.stopPropagation();
                  setActiveModal('shortcuts');
                }}
                className="px-2 py-0.5 rounded-md bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] text-[10px] font-mono text-[var(--accent-primary-soft)] hover:brightness-110"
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
                <Sparkles className="w-4 h-4 text-[var(--accent-primary-soft)]" />
                <span>{t.app.createSample}</span>
              </button>
            </div>

            <div className="hidden sm:inline-flex items-center gap-1.5 text-[11px] text-[var(--chrome-muted)]">
              <ShieldCheck className="w-3.5 h-3.5 text-emerald-500" />
              <span>{lang === 'vi' ? 'Bảo mật nội bộ' : 'Private & Offline'}</span>
            </div>
          </div>
        </section>

        {/* Right Zone (5/12): Editorial Bento (Quick Tools + Recent Documents) */}
        <div className="lg:col-span-5 flex flex-col gap-5">
          {/* Quick Studio Actions with macOS Semantic Muted Icons */}
          <section className="glass-island rounded-[22px] p-6">
            <div className="flex items-center justify-between mb-4">
              <h2 className="text-[11px] font-semibold uppercase tracking-[0.14em] text-[var(--chrome-secondary)]">
                {t.app.quickActions}
              </h2>
              <span className="text-[10px] font-mono text-[var(--chrome-muted)]">4 TOOLS</span>
            </div>

            <div className="grid grid-cols-2 gap-3">
              <button
                onClick={() => setActiveModal('mergeSplit')}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-amber-500/12 border border-amber-500/25 flex items-center justify-center mb-3">
                  <GitMerge className="w-4 h-4 text-amber-500" />
                </div>
                <div className="text-[12.5px] font-semibold text-[var(--chrome-platinum)] leading-snug">
                  {t.app.mergeAction}
                </div>
                <div className="text-[11px] text-[var(--chrome-muted)] mt-0.5">Rust minpdf-core</div>
              </button>

              <button
                onClick={handleImagesToPdf}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-sky-500/12 border border-sky-500/25 flex items-center justify-center mb-3">
                  <ImagePlus className="w-4 h-4 text-sky-500" />
                </div>
                <div className="text-[12.5px] font-semibold text-[var(--chrome-platinum)] leading-snug">
                  {t.app.imagesToPdfAction}
                </div>
                <div className="text-[11px] text-[var(--chrome-muted)] mt-0.5">PNG / JPG / WebP</div>
              </button>

              <button
                onClick={() => openAndLaunchModal('ocr')}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-emerald-500/12 border border-emerald-500/25 flex items-center justify-center mb-3">
                  <ScanText className="w-4 h-4 text-emerald-500" />
                </div>
                <div className="text-[12.5px] font-semibold text-[var(--chrome-platinum)] leading-snug">
                  {t.app.ocrAction}
                </div>
                <div className="text-[11px] text-[var(--chrome-muted)] mt-0.5">vie + eng offline</div>
              </button>

              <button
                onClick={() => openAndLaunchModal('convert')}
                className="studio-action-tile rounded-2xl p-4 text-left group"
              >
                <div className="w-9 h-9 rounded-xl bg-rose-500/12 border border-rose-500/25 flex items-center justify-center mb-3">
                  <Minimize2 className="w-4 h-4 text-rose-500" />
                </div>
                <div className="text-[12.5px] font-semibold text-[var(--chrome-platinum)] leading-snug">
                  {t.app.compressAction}
                </div>
                <div className="text-[11px] text-[var(--chrome-muted)] mt-0.5">Flate + Image</div>
              </button>
            </div>
          </section>

          {/* Recent Documents Studio List */}
          <section className="glass-island rounded-[22px] p-6 flex-1 flex flex-col min-h-[206px]">
            <div className="flex items-center justify-between mb-3.5">
              <div className="flex items-center gap-2">
                <h2 className="text-[11px] font-semibold uppercase tracking-[0.14em] text-[var(--chrome-secondary)]">
                  {t.app.recentFiles}
                </h2>
                {recentFiles.length > 0 && (
                  <span className="px-1.5 py-0.5 rounded-full bg-[var(--surface-subtle)] border border-[var(--border-hairline)] text-[10px] font-mono tabular-nums text-[var(--chrome-secondary)]">
                    {recentFiles.length}
                  </span>
                )}
              </div>
              <div className="flex items-center gap-1.5">
                {recentFiles.length > 0 && (
                  <button
                    type="button"
                    onClick={() => clearRecentFiles()}
                    title={lang === 'vi' ? 'Xóa toàn bộ tệp gần đây' : 'Clear all recent files'}
                    className="glass-ghost-btn h-6 px-2 rounded-lg text-[10.5px] text-[var(--chrome-muted)] hover:text-rose-400"
                  >
                    <Trash2 className="w-3 h-3" />
                    <span>{lang === 'vi' ? 'Xóa tất cả' : 'Clear'}</span>
                  </button>
                )}
                <Clock className="w-3.5 h-3.5 text-[var(--chrome-muted)]" />
              </div>
            </div>

            {recentFiles.length === 0 ? (
              <div className="flex-1 flex flex-col items-center justify-center text-center py-6 px-4 rounded-2xl bg-[var(--surface-subtle)] border border-[var(--border-hairline)]">
                <div className="w-10 h-10 rounded-full bg-[var(--surface-card)] border border-[var(--border-hairline)] flex items-center justify-center mb-2.5">
                  <FileText className="w-4 h-4 text-[var(--chrome-muted)]" />
                </div>
                <span className="text-xs font-medium text-[var(--chrome-secondary)]">
                  {t.app.noRecentFiles}
                </span>
                <span className="text-[11px] text-[var(--chrome-muted)] mt-1">
                  {lang === 'vi'
                    ? 'Tệp bạn mở gần đây sẽ xuất hiện tại đây.'
                    : 'Documents you open will appear here.'}
                </span>
              </div>
            ) : (
              <div className="flex flex-col gap-1 overflow-y-auto max-h-52 -mx-1 px-1">
                {recentFiles.slice(0, 6).map((rf) => (
                  <div
                    key={rf.id}
                    className="group flex items-center justify-between gap-2 px-3 py-2 rounded-xl bg-transparent hover:bg-[var(--surface-hover)] border border-transparent hover:border-[var(--border-hairline)]"
                  >
                    <button
                      type="button"
                      onClick={() => handleOpenRecent(rf.filePath)}
                      className="flex items-center gap-3 min-w-0 flex-1 text-left"
                    >
                      <div className="w-8 h-8 rounded-lg bg-[var(--surface-subtle)] border border-[var(--border-hairline)] group-hover:border-[var(--border-accent)] flex items-center justify-center shrink-0">
                        <FileText className="w-3.5 h-3.5 text-[var(--chrome-secondary)] group-hover:text-[var(--accent-primary-soft)]" />
                      </div>
                      <div className="min-w-0">
                        <div className="text-xs font-medium text-[var(--chrome-platinum)] truncate">
                          {rf.name}
                        </div>
                        <div className="text-[11px] text-[var(--chrome-muted)] font-mono tabular-nums mt-0.5">
                          {rf.pageCount} {t.app.pages} • {formatBytes(rf.sizeBytes)}
                        </div>
                      </div>
                    </button>
                    <div className="flex items-center gap-1 shrink-0">
                      <button
                        type="button"
                        onClick={() => removeRecentFile(rf.id)}
                        aria-label={lang === 'vi' ? 'Xóa khỏi danh sách gần đây' : 'Remove from recent'}
                        title={lang === 'vi' ? 'Xóa khỏi danh sách' : 'Remove'}
                        className="opacity-0 group-hover:opacity-80 hover:!opacity-100 p-1 rounded-md text-[var(--chrome-muted)] hover:text-rose-400 hover:bg-[var(--surface-subtle)] transition"
                      >
                        <X className="w-3.5 h-3.5" />
                      </button>
                      <ArrowUpRight className="w-3.5 h-3.5 text-[var(--chrome-muted)] opacity-0 group-hover:opacity-100 group-hover:text-[var(--accent-primary-soft)] pointer-events-none" />
                    </div>
                  </div>
                ))}
              </div>
            )}
          </section>
        </div>
      </div>
    </div>
  );
};
