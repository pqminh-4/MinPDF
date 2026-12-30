import React, { useState } from 'react';
import {
  CheckCircle2,
  Database,
  FileText,
  Languages,
  Monitor,
  Settings,
  Trash2,
  User,
  X,
} from 'lucide-react';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { ObsidianSlider, ObsidianSwitch } from '@/components/common/StudioControls';
import { GlassModalShell } from '@/components/common/GlassModalShell';
import {
  clearAllAutosaveDrafts,
  clearSavedSessionState,
} from '@/services/storage/autosaveService';
import type { PaperTheme, ViewLayoutMode } from '@/types/pdf';

export const SettingsModal: React.FC = () => {
  const { lang, setLanguage } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);

  const authorName = useWorkspaceStore((s) => s.authorName);
  const setAuthorName = useWorkspaceStore((s) => s.setAuthorName);
  const paperTheme = useWorkspaceStore((s) => s.paperTheme);
  const setPaperTheme = useWorkspaceStore((s) => s.setPaperTheme);
  const viewLayout = useWorkspaceStore((s) => s.viewLayout);
  const setViewLayout = useWorkspaceStore((s) => s.setViewLayout);
  const defaultZoom = useWorkspaceStore((s) => s.defaultZoom);
  const setDefaultZoom = useWorkspaceStore((s) => s.setDefaultZoom);
  const leftDockOpen = useWorkspaceStore((s) => s.leftDockOpen);
  const setLeftDock = useWorkspaceStore((s) => s.setLeftDock);
  const autosaveEnabled = useWorkspaceStore((s) => s.autosaveEnabled);
  const setAutosaveEnabled = useWorkspaceStore((s) => s.setAutosaveEnabled);
  const restoreSessionEnabled = useWorkspaceStore((s) => s.restoreSessionEnabled);
  const setRestoreSessionEnabled = useWorkspaceStore((s) => s.setRestoreSessionEnabled);
  const recentFilesCount = useWorkspaceStore((s) => s.recentFiles.length);
  const clearRecentFiles = useWorkspaceStore((s) => s.clearRecentFiles);
  const pushToast = useWorkspaceStore((s) => s.pushToast);

  const [clearingDrafts, setClearingDrafts] = useState(false);

  const isOpen = activeModal === 'settings';
  const close = () => setActiveModal(null);

  const paperOptions: Array<{ id: PaperTheme; labelVi: string; labelEn: string }> = [
    { id: 'original', labelVi: 'Giấy gốc (Sáng)', labelEn: 'Original Paper' },
    { id: 'obsidian', labelVi: 'Obsidian Tối', labelEn: 'Obsidian Dark' },
    { id: 'sepia', labelVi: 'Sepia Ấm', labelEn: 'Warm Sepia' },
    { id: 'slate', labelVi: 'Xanh Đêm', labelEn: 'Slate Night' },
  ];

  const layoutOptions: Array<{ id: ViewLayoutMode; labelVi: string; labelEn: string }> = [
    { id: 'continuous', labelVi: 'Cuộn liên tục', labelEn: 'Continuous' },
    { id: 'single', labelVi: 'Từng trang', labelEn: 'Single Page' },
    { id: 'spread', labelVi: 'Hai trang (Sách)', labelEn: 'Two-Page Spread' },
  ];

  const handleClearAutosaves = async () => {
    setClearingDrafts(true);
    try {
      await clearAllAutosaveDrafts();
      clearSavedSessionState();
      pushToast(
        lang === 'vi'
          ? 'Đã xóa toàn bộ bản nháp tự động lưu và phiên đọc trước'
          : 'Cleared all autosave drafts and saved reading session',
        'emerald'
      );
    } finally {
      setClearingDrafts(false);
    }
  };

  return (
    <GlassModalShell
      open={isOpen}
      onClose={close}
      ariaLabel={lang === 'vi' ? 'Cài đặt MinPDF' : 'MinPDF Settings'}
      maxWidthClass="max-w-2xl"
    >
      <div className="flex flex-col max-h-[86vh]">
        {/* Header */}
        <div className="px-6 py-4 border-b border-[var(--border-hairline)] flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-xl bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] flex items-center justify-center">
              <Settings className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-[var(--chrome-platinum)]">
                {lang === 'vi' ? 'Cài Đặt Ứng Dụng' : 'Application Settings'}
              </h2>
              <p className="text-[11px] text-[var(--chrome-muted)]">
                {lang === 'vi'
                  ? 'Tùy chỉnh hiển thị, khôi phục phiên và tự động lưu cục bộ'
                  : 'Configure reading defaults, session restore, and local autosave'}
              </p>
            </div>
          </div>
          <button
            type="button"
            onClick={close}
            aria-label={lang === 'vi' ? 'Đóng' : 'Close'}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        <div className="flex-1 overflow-y-auto p-6 flex flex-col gap-5">
          {/* General & Identity */}
          <section className="rounded-2xl bg-[var(--surface-subtle)] border border-[var(--border-hairline)] p-4 flex flex-col gap-3.5">
            <div className="flex items-center gap-2 text-xs font-semibold text-[var(--chrome-platinum)]">
              <User className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>{lang === 'vi' ? 'Chung & Tác giả' : 'General & Author'}</span>
            </div>

            <div className="grid grid-cols-1 sm:grid-cols-2 gap-3">
              <label className="flex flex-col gap-1.5">
                <span className="text-[11px] text-[var(--chrome-secondary)] flex items-center gap-1.5">
                  <Languages className="w-3 h-3" />
                  {lang === 'vi' ? 'Ngôn ngữ giao diện' : 'Interface Language'}
                </span>
                <div className="grid grid-cols-2 gap-1.5">
                  <button
                    type="button"
                    data-active={lang === 'vi'}
                    onClick={() => setLanguage('vi')}
                    className="glass-pill-btn h-8 rounded-xl text-xs font-medium"
                  >
                    Tiếng Việt
                  </button>
                  <button
                    type="button"
                    data-active={lang === 'en'}
                    onClick={() => setLanguage('en')}
                    className="glass-pill-btn h-8 rounded-xl text-xs font-medium"
                  >
                    English
                  </button>
                </div>
              </label>

              <label className="flex flex-col gap-1.5">
                <span className="text-[11px] text-[var(--chrome-secondary)]">
                  {lang === 'vi' ? 'Tên tác giả chú thích' : 'Annotation Author Name'}
                </span>
                <input
                  type="text"
                  value={authorName}
                  onChange={(e) => setAuthorName(e.target.value)}
                  placeholder="MinPDF User"
                  className="h-8 px-3 rounded-xl bg-[var(--surface-card)] border border-[var(--border-hairline)] text-xs text-[var(--chrome-platinum)] focus:outline-none focus:border-[var(--accent-primary)]"
                />
              </label>
            </div>
          </section>

          {/* Reading & Viewport Defaults */}
          <section className="rounded-2xl bg-[var(--surface-subtle)] border border-[var(--border-hairline)] p-4 flex flex-col gap-4">
            <div className="flex items-center gap-2 text-xs font-semibold text-[var(--chrome-platinum)]">
              <Monitor className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>{lang === 'vi' ? 'Hiển thị & Đọc tài liệu' : 'Reading & Viewport Defaults'}</span>
            </div>

            <div className="flex flex-col gap-1.5">
              <span className="text-[11px] text-[var(--chrome-secondary)]">
                {lang === 'vi' ? 'Chủ đề giấy mặc định' : 'Default Paper Theme'}
              </span>
              <div className="grid grid-cols-2 sm:grid-cols-4 gap-1.5">
                {paperOptions.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    data-active={paperTheme === opt.id}
                    onClick={() => setPaperTheme(opt.id)}
                    className="glass-pill-btn h-8 px-2 rounded-xl text-[11px] font-medium"
                  >
                    {lang === 'vi' ? opt.labelVi : opt.labelEn}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex flex-col gap-1.5">
              <span className="text-[11px] text-[var(--chrome-secondary)]">
                {lang === 'vi' ? 'Bố cục trang mặc định' : 'Default Page Layout'}
              </span>
              <div className="grid grid-cols-3 gap-1.5">
                {layoutOptions.map((opt) => (
                  <button
                    key={opt.id}
                    type="button"
                    data-active={viewLayout === opt.id}
                    onClick={() => setViewLayout(opt.id)}
                    className="glass-pill-btn h-8 px-2 rounded-xl text-[11px] font-medium"
                  >
                    {lang === 'vi' ? opt.labelVi : opt.labelEn}
                  </button>
                ))}
              </div>
            </div>

            <div className="flex flex-col gap-1.5">
              <div className="flex items-center justify-between text-[11px]">
                <span className="text-[var(--chrome-secondary)]">
                  {lang === 'vi' ? 'Tỷ lệ thu phóng mặc định khi mở tệp' : 'Default Zoom for New Documents'}
                </span>
                <span className="font-mono font-semibold text-[var(--accent-primary)]">
                  {Math.round(defaultZoom * 100)}%
                </span>
              </div>
              <ObsidianSlider
                min={50}
                max={250}
                step={5}
                value={Math.round(defaultZoom * 100)}
                onChange={(v) => setDefaultZoom(v / 100)}
              />
            </div>

            <ObsidianSwitch
              label={lang === 'vi' ? 'Mở thanh điều hướng bên trái mặc định' : 'Show left navigation sidebar by default'}
              checked={leftDockOpen}
              onChange={(v) => setLeftDock(v)}
            />
          </section>

          {/* Autosave, Crash Recovery & Session */}
          <section className="rounded-2xl bg-[var(--surface-subtle)] border border-[var(--border-hairline)] p-4 flex flex-col gap-3.5">
            <div className="flex items-center gap-2 text-xs font-semibold text-[var(--chrome-platinum)]">
              <Database className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
              <span>{lang === 'vi' ? 'Tự động lưu & Khôi phục phiên' : 'Autosave & Session Restore'}</span>
            </div>

            <ObsidianSwitch
              label={
                lang === 'vi'
                  ? 'Tự động lưu bản nháp chỉnh sửa vào bộ nhớ cục bộ (khôi phục khi tắt đột ngột)'
                  : 'Autosave edit drafts locally to IndexedDB (crash recovery)'
              }
              checked={autosaveEnabled}
              onChange={(v) => setAutosaveEnabled(v)}
            />

            <ObsidianSwitch
              label={
                lang === 'vi'
                  ? 'Khôi phục các tab và vị trí trang đã mở khi khởi động lại (Desktop)'
                  : 'Restore open tabs and last page on Desktop startup'
              }
              checked={restoreSessionEnabled}
              onChange={(v) => setRestoreSessionEnabled(v)}
            />

            <div className="pt-2 border-t border-[var(--border-hairline)] flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                disabled={recentFilesCount === 0}
                onClick={() => {
                  clearRecentFiles();
                  pushToast(
                    lang === 'vi' ? 'Đã xóa danh sách tệp gần đây' : 'Cleared recent files list',
                    'emerald'
                  );
                }}
                className="glass-pill-btn h-8 px-3 rounded-xl text-xs text-rose-400 disabled:opacity-40"
              >
                <FileText className="w-3.5 h-3.5" />
                <span>
                  {lang === 'vi'
                    ? `Xóa tệp gần đây (${recentFilesCount})`
                    : `Clear recent files (${recentFilesCount})`}
                </span>
              </button>

              <button
                type="button"
                disabled={clearingDrafts}
                onClick={handleClearAutosaves}
                className="glass-pill-btn h-8 px-3 rounded-xl text-xs text-amber-400"
              >
                <Trash2 className="w-3.5 h-3.5" />
                <span>
                  {lang === 'vi' ? 'Xóa bộ nhớ nháp Autosave' : 'Clear Autosave Drafts'}
                </span>
              </button>
            </div>
          </section>
        </div>

        {/* Footer */}
        <div className="px-6 py-3.5 border-t border-[var(--border-hairline)] flex items-center justify-between">
          <span className="text-[11px] text-[var(--chrome-muted)] flex items-center gap-1.5">
            <CheckCircle2 className="w-3.5 h-3.5 text-emerald-500" />
            {lang === 'vi' ? 'Mọi cài đặt được lưu tự động' : 'All changes are saved automatically'}
          </span>
          <button
            type="button"
            onClick={close}
            className="glass-cta-btn h-8 px-4 rounded-xl text-xs"
          >
            {lang === 'vi' ? 'Hoàn tất' : 'Done'}
          </button>
        </div>
      </div>
    </GlassModalShell>
  );
};
