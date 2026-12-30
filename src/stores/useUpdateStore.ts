import { create } from 'zustand';
import {
  checkForAppUpdate,
  FALLBACK_APP_VERSION,
  getSkippedUpdateVersion,
  GITHUB_RELEASES_URL,
  relaunchApp,
  setSkippedUpdateVersion,
  type AvailableUpdateHandle,
} from '@/services/updater/updaterService';

export type UpdateStatus =
  | 'idle'
  | 'checking'
  | 'available'
  | 'up-to-date'
  | 'downloading'
  | 'installing'
  | 'ready-to-restart'
  | 'error';

export interface UpdateState {
  status: UpdateStatus;
  currentVersion: string;
  availableVersion: string | null;
  releaseDate: string | null;
  releaseNotes: string;
  releaseUrl: string;
  canInstallInApp: boolean;
  downloadedBytes: number;
  totalBytes: number;
  progressPercent: number;
  modalOpen: boolean;
  skippedVersion: string | null;
  errorMessage: string | null;
  lastCheckedAt: number | null;
  activeHandle: AvailableUpdateHandle | null;

  openUpdateModal: () => void;
  closeUpdateModal: () => void;
  checkForUpdates: (opts?: { silent?: boolean }) => Promise<void>;
  startDownloadAndInstall: () => Promise<void>;
  triggerRelaunch: () => Promise<void>;
  skipAvailableVersion: () => void;
  clearSkippedVersion: () => void;
}

export const useUpdateStore = create<UpdateState>((set, get) => ({
  status: 'idle',
  currentVersion: FALLBACK_APP_VERSION,
  availableVersion: null,
  releaseDate: null,
  releaseNotes: '',
  releaseUrl: GITHUB_RELEASES_URL,
  canInstallInApp: false,
  downloadedBytes: 0,
  totalBytes: 0,
  progressPercent: 0,
  modalOpen: false,
  skippedVersion: getSkippedUpdateVersion(),
  errorMessage: null,
  lastCheckedAt: null,
  activeHandle: null,

  openUpdateModal: () => set({ modalOpen: true }),
  closeUpdateModal: () => set({ modalOpen: false }),

  checkForUpdates: async (opts = {}) => {
    const { silent = false } = opts;
    if (get().status === 'downloading' || get().status === 'installing') return;

    set({
      status: 'checking',
      errorMessage: null,
      modalOpen: silent ? get().modalOpen : true,
    });

    try {
      const outcome = await checkForAppUpdate();
      if (outcome.available && outcome.update) {
        const nextVersion = outcome.update.version;
        const skipped = get().skippedVersion;
        const isSkipped = Boolean(silent && skipped && skipped === nextVersion);

        set({
          status: isSkipped ? 'idle' : 'available',
          currentVersion: outcome.currentVersion,
          availableVersion: nextVersion,
          releaseDate: outcome.update.date || null,
          releaseNotes: outcome.update.body,
          releaseUrl: outcome.update.releaseUrl,
          canInstallInApp: outcome.update.canInstallInApp,
          activeHandle: outcome.update,
          lastCheckedAt: Date.now(),
          errorMessage: null,
        });
      } else {
        set({
          status: 'up-to-date',
          currentVersion: outcome.currentVersion,
          availableVersion: null,
          activeHandle: null,
          lastCheckedAt: Date.now(),
          errorMessage: null,
        });
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({
        status: silent ? 'idle' : 'error',
        errorMessage: silent ? null : msg,
        lastCheckedAt: Date.now(),
      });
    }
  },

  startDownloadAndInstall: async () => {
    const handle = get().activeHandle;
    if (!handle) return;

    if (!handle.canInstallInApp) {
      await handle.downloadAndInstall();
      return;
    }

    set({
      status: 'downloading',
      downloadedBytes: 0,
      totalBytes: 0,
      progressPercent: 0,
      errorMessage: null,
    });

    try {
      let downloaded = 0;
      let total = 0;
      await handle.downloadAndInstall((ev) => {
        if (ev.event === 'Started') {
          total = ev.contentLength || 0;
          set({ totalBytes: total, downloadedBytes: 0, progressPercent: 0 });
        } else if (ev.event === 'Progress') {
          downloaded += ev.chunkLength || 0;
          const pct = total > 0 ? Math.min(100, Math.round((downloaded / total) * 100)) : 50;
          set({ downloadedBytes: downloaded, progressPercent: pct });
        } else if (ev.event === 'Finished') {
          set({ status: 'installing', progressPercent: 100 });
        }
      });

      set({ status: 'ready-to-restart', progressPercent: 100 });
      await relaunchApp();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ status: 'error', errorMessage: msg });
    }
  },

  triggerRelaunch: async () => {
    try {
      await relaunchApp();
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      set({ status: 'error', errorMessage: msg });
    }
  },

  skipAvailableVersion: () => {
    const version = get().availableVersion;
    if (version) {
      setSkippedUpdateVersion(version);
      set({
        skippedVersion: version,
        status: 'idle',
        modalOpen: false,
      });
    }
  },

  clearSkippedVersion: () => {
    setSkippedUpdateVersion(null);
    set({ skippedVersion: null });
  },
}));
