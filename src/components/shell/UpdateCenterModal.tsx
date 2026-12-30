import React from 'react';
import {
  AlertTriangle,
  ArrowRight,
  CheckCircle2,
  Download,
  ExternalLink,
  RefreshCw,
  RotateCw,
  ShieldCheck,
  Sparkles,
  X,
} from 'lucide-react';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import { useTranslation } from '@/i18n/useTranslation';
import { MinPdfLogo } from '@/components/brand/MinPdfLogo';
import { GlassModalShell } from '@/components/common/GlassModalShell';

function formatMb(bytes: number): string {
  if (!bytes || bytes <= 0) return '0 MB';
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export const UpdateCenterModal: React.FC = () => {
  const { t } = useTranslation();
  const modalOpen = useUpdateStore((s) => s.modalOpen);
  const status = useUpdateStore((s) => s.status);
  const currentVersion = useUpdateStore((s) => s.currentVersion);
  const availableVersion = useUpdateStore((s) => s.availableVersion);
  const releaseDate = useUpdateStore((s) => s.releaseDate);
  const releaseNotes = useUpdateStore((s) => s.releaseNotes);
  const releaseUrl = useUpdateStore((s) => s.releaseUrl);
  const canInstallInApp = useUpdateStore((s) => s.canInstallInApp);
  const downloadedBytes = useUpdateStore((s) => s.downloadedBytes);
  const totalBytes = useUpdateStore((s) => s.totalBytes);
  const progressPercent = useUpdateStore((s) => s.progressPercent);
  const errorMessage = useUpdateStore((s) => s.errorMessage);

  const closeUpdateModal = useUpdateStore((s) => s.closeUpdateModal);
  const checkForUpdates = useUpdateStore((s) => s.checkForUpdates);
  const startDownloadAndInstall = useUpdateStore((s) => s.startDownloadAndInstall);
  const triggerRelaunch = useUpdateStore((s) => s.triggerRelaunch);
  const skipAvailableVersion = useUpdateStore((s) => s.skipAvailableVersion);

  if (!modalOpen) return null;

  const isBusy = status === 'checking' || status === 'downloading' || status === 'installing';
  const formattedDate = releaseDate
    ? new Date(releaseDate).toLocaleDateString('vi-VN', {
        year: 'numeric',
        month: 'short',
        day: 'numeric',
      })
    : null;

  return (
    <GlassModalShell
      open={modalOpen}
      onClose={() => {
        if (!isBusy) closeUpdateModal();
      }}
      closeOnBackdrop={!isBusy}
      closeOnEscape={!isBusy}
      ariaLabel={t.updater.title}
      maxWidthClass="max-w-lg"
      containerClassName="rounded-[26px]"
    >
        {/* Header */}
        <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-3">
            <MinPdfLogo variant="mark" size={34} />
            <div>
              <h2 className="text-sm font-semibold text-[#F8FAFC]">{t.updater.title}</h2>
              <div className="flex items-center gap-1.5 text-[11px] text-[#94A3B8] mt-0.5">
                <ShieldCheck className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                <span>Ed25519 Signed • GitHub Releases</span>
              </div>
            </div>
          </div>
          <button
            disabled={isBusy}
            onClick={closeUpdateModal}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
            aria-label={t.app.close}
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        <div className="p-6 space-y-4">
          {/* Checking */}
          {status === 'checking' && (
            <div className="glass-well rounded-2xl p-6 flex flex-col items-center justify-center gap-3 text-center">
              <RefreshCw className="w-7 h-7 text-[var(--accent-primary)] animate-spin" />
              <div className="text-sm font-medium text-[#E2E8F0]">{t.updater.checking}</div>
              <div className="text-xs font-mono text-[#64748B]">v{currentVersion}</div>
            </div>
          )}

          {/* Up to Date */}
          {(status === 'up-to-date' || status === 'idle') && (
            <div className="glass-well rounded-2xl p-6 flex flex-col items-center justify-center gap-2.5 text-center">
              <CheckCircle2 className="w-8 h-8 text-emerald-400" />
              <div className="text-sm font-semibold text-[#E2E8F0]">{t.updater.upToDate}</div>
              <div className="text-xs font-mono text-[var(--accent-primary)]">MinPDF v{currentVersion}</div>
              <div className="mt-2 flex items-center gap-2">
                <button
                  onClick={() => checkForUpdates({ silent: false })}
                  className="glass-pill-btn px-3.5 py-2 rounded-xl text-xs"
                >
                  <RefreshCw className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                  <span>{t.updater.checkAgain}</span>
                </button>
                <button
                  type="button"
                  onClick={() => void getPlatformBridge().openExternalUrl(releaseUrl)}
                  className="glass-pill-btn px-3.5 py-2 rounded-xl text-xs"
                >
                  <ExternalLink className="w-3.5 h-3.5 text-[var(--accent-secondary)]" />
                  <span>GitHub Releases</span>
                </button>
              </div>
            </div>
          )}

          {/* Error */}
          {status === 'error' && (
            <div className="glass-well rounded-2xl p-5 border border-rose-500/30 space-y-3">
              <div className="flex items-center gap-2 text-rose-300 text-sm font-semibold">
                <AlertTriangle className="w-4 h-4 shrink-0" />
                <span>{t.updater.checkFailed}</span>
              </div>
              {errorMessage && (
                <p className="text-xs font-mono text-rose-200/80 break-words">{errorMessage}</p>
              )}
              <div className="flex items-center gap-2 pt-1">
                <button
                  onClick={() => checkForUpdates({ silent: false })}
                  className="glass-pill-btn px-3.5 py-2 rounded-xl text-xs"
                >
                  <RefreshCw className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                  <span>{t.updater.checkAgain}</span>
                </button>
                <button
                  type="button"
                  onClick={() => void getPlatformBridge().openExternalUrl(releaseUrl)}
                  className="glass-pill-btn px-3.5 py-2 rounded-xl text-xs"
                >
                  <ExternalLink className="w-3.5 h-3.5 text-[var(--accent-secondary)]" />
                  <span>{t.updater.openGithub}</span>
                </button>
              </div>
            </div>
          )}

          {/* Available / Downloading / Installing / Ready */}
          {(status === 'available' ||
            status === 'downloading' ||
            status === 'installing' ||
            status === 'ready-to-restart') && (
            <>
              {/* Version Transition Badge */}
              <div className="glass-well rounded-2xl p-4 flex items-center justify-between gap-3">
                <div className="flex items-center gap-2.5">
                  <Sparkles className="w-4 h-4 text-[var(--accent-primary)]" />
                  <span className="text-xs font-semibold text-[#E2E8F0]">
                    {t.updater.newVersionAvailable}
                  </span>
                </div>
                <div className="flex items-center gap-1.5 text-xs font-mono">
                  <span className="px-2 py-0.5 rounded-lg bg-[var(--surface-subtle)] text-[var(--chrome-secondary)]">
                    v{currentVersion}
                  </span>
                  <ArrowRight className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                  <span className="px-2 py-0.5 rounded-lg bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] text-[var(--accent-primary)] font-bold">
                    v{availableVersion}
                  </span>
                </div>
              </div>

              {/* Release Notes */}
              <div className="space-y-1.5">
                <div className="flex items-center justify-between text-[11px] uppercase tracking-wider text-[#94A3B8]">
                  <span>{t.updater.releaseNotes}</span>
                  {formattedDate && <span className="font-mono">{formattedDate}</span>}
                </div>
                <div className="glass-well rounded-2xl p-4 max-h-48 overflow-y-auto text-xs text-[#CBD5E1] whitespace-pre-wrap leading-relaxed">
                  {releaseNotes.trim() || t.updater.defaultNotes}
                </div>
              </div>

              {/* Live Download & Install Progress */}
              {(status === 'downloading' || status === 'installing') && (
                <div className="glass-well rounded-2xl p-4 space-y-2">
                  <div className="flex items-center justify-between text-xs">
                    <span className="text-[var(--accent-primary)] font-medium">
                      {status === 'installing' ? t.updater.installing : t.updater.downloading}
                    </span>
                    <span className="font-mono text-[#E2E8F0]">
                      {totalBytes > 0
                        ? `${formatMb(downloadedBytes)} / ${formatMb(totalBytes)} (${progressPercent}%)`
                        : `${progressPercent}%`}
                    </span>
                  </div>
                  <div className="w-full h-2 rounded-full bg-[var(--surface-subtle)] overflow-hidden">
                    <div
                      className="h-full bg-gradient-to-r from-[var(--accent-primary)] to-[var(--accent-secondary)] transition-all duration-150"
                      style={{ width: `${Math.max(4, progressPercent)}%` }}
                    />
                  </div>
                </div>
              )}

              {/* Actions */}
              <div className="flex flex-wrap items-center justify-between gap-2 pt-1">
                {status === 'available' && (
                  <>
                    <button
                      onClick={skipAvailableVersion}
                      className="text-xs text-[#64748B] hover:text-[#CBD5E1] transition px-2 py-1"
                    >
                      {t.updater.skipVersion}
                    </button>
                    <div className="flex items-center gap-2">
                      <button
                        onClick={closeUpdateModal}
                        className="glass-pill-btn px-3.5 py-2 rounded-2xl text-xs"
                      >
                        {t.updater.later}
                      </button>
                      <button
                        onClick={startDownloadAndInstall}
                        className="glass-cta-btn px-4 py-2 rounded-2xl text-xs"
                      >
                        {canInstallInApp ? (
                          <Download className="w-3.5 h-3.5" />
                        ) : (
                          <ExternalLink className="w-3.5 h-3.5" />
                        )}
                        <span>
                          {canInstallInApp ? t.updater.updateAndRestart : t.updater.openGithub}
                        </span>
                      </button>
                    </div>
                  </>
                )}

                {status === 'ready-to-restart' && (
                  <button
                    onClick={triggerRelaunch}
                    className="glass-cta-btn w-full py-2.5 rounded-2xl text-xs"
                  >
                    <RotateCw className="w-3.5 h-3.5" />
                    <span>{t.updater.restartNow}</span>
                  </button>
                )}
              </div>
            </>
          )}
        </div>
    </GlassModalShell>
  );
};
