import pkg from '../../../package.json';
import { isTauriRuntime } from '@/services/platform/platformBridge';

export const GITHUB_REPO = 'pqminh-4/MinPDF';
export const GITHUB_RELEASES_URL = `https://github.com/${GITHUB_REPO}/releases`;
export const GITHUB_LATEST_API_URL = `https://api.github.com/repos/${GITHUB_REPO}/releases/latest`;
export const FALLBACK_APP_VERSION: string = pkg.version || '3.3.0';

const SKIPPED_VERSION_KEY = 'minpdf_skipped_update_version_v1';

export interface UpdateDownloadProgress {
  event: 'Started' | 'Progress' | 'Finished';
  contentLength?: number;
  chunkLength?: number;
}

export interface AvailableUpdateHandle {
  currentVersion: string;
  version: string;
  date?: string;
  body: string;
  releaseUrl: string;
  canInstallInApp: boolean;
  downloadAndInstall: (onProgress?: (ev: UpdateDownloadProgress) => void) => Promise<void>;
}

export interface UpdateCheckOutcome {
  available: boolean;
  currentVersion: string;
  update?: AvailableUpdateHandle;
}

/**
 * Compares two SemVer 2.0.0 strings (e.g. "3.3.0-rc.1" < "3.3.0", "v1.1.9" < "1.2.0").
 * Returns -1 if a < b, 0 if equal, 1 if a > b.
 */
export function compareSemver(a: string, b: string): -1 | 0 | 1 {
  const parse = (raw: string) => {
    const cleaned = raw.trim().replace(/^v/i, '').split('+')[0];
    const dashIdx = cleaned.indexOf('-');
    const coreStr = dashIdx >= 0 ? cleaned.slice(0, dashIdx) : cleaned;
    const preStr = dashIdx >= 0 ? cleaned.slice(dashIdx + 1) : '';
    const core = coreStr.split('.').map((n) => parseInt(n, 10) || 0);
    const pre = preStr ? preStr.split('.').filter(Boolean) : [];
    return { core, pre };
  };

  const pa = parse(a);
  const pb = parse(b);
  const len = Math.max(pa.core.length, pb.core.length, 3);
  for (let i = 0; i < len; i++) {
    const na = pa.core[i] ?? 0;
    const nb = pb.core[i] ?? 0;
    if (na < nb) return -1;
    if (na > nb) return 1;
  }

  // SemVer 2.0.0 §11: A normal version has higher precedence than a pre-release version
  if (pa.pre.length === 0 && pb.pre.length === 0) return 0;
  if (pa.pre.length > 0 && pb.pre.length === 0) return -1;
  if (pa.pre.length === 0 && pb.pre.length > 0) return 1;

  const preLen = Math.max(pa.pre.length, pb.pre.length);
  for (let i = 0; i < preLen; i++) {
    const ia = pa.pre[i];
    const ib = pb.pre[i];
    if (ia === undefined) return -1;
    if (ib === undefined) return 1;
    const numA = /^\d+$/.test(ia);
    const numB = /^\d+$/.test(ib);
    if (numA && numB) {
      const va = parseInt(ia, 10);
      const vb = parseInt(ib, 10);
      if (va < vb) return -1;
      if (va > vb) return 1;
    } else if (numA && !numB) {
      return -1;
    } else if (!numA && numB) {
      return 1;
    } else if (ia < ib) {
      return -1;
    } else if (ia > ib) {
      return 1;
    }
  }
  return 0;
}

export function getSkippedUpdateVersion(): string | null {
  try {
    return localStorage.getItem(SKIPPED_VERSION_KEY);
  } catch {
    return null;
  }
}

export function setSkippedUpdateVersion(version: string | null): void {
  try {
    if (!version) localStorage.removeItem(SKIPPED_VERSION_KEY);
    else localStorage.setItem(SKIPPED_VERSION_KEY, version);
  } catch {
    // ignore storage quota / headless errors
  }
}

export async function getCurrentAppVersion(): Promise<string> {
  if (isTauriRuntime()) {
    try {
      const { getVersion } = await import('@tauri-apps/api/app');
      return await getVersion();
    } catch {
      return FALLBACK_APP_VERSION;
    }
  }
  return FALLBACK_APP_VERSION;
}

export async function relaunchApp(): Promise<void> {
  if (isTauriRuntime()) {
    const { relaunch } = await import('@tauri-apps/plugin-process');
    await relaunch();
  } else {
    window.location.reload();
  }
}

export async function checkForAppUpdate(): Promise<UpdateCheckOutcome> {
  const currentVersion = await getCurrentAppVersion();

  // 1. Native Tauri Desktop: signed Ed25519 update check via Rust tauri-plugin-updater
  if (isTauriRuntime()) {
    const { check } = await import('@tauri-apps/plugin-updater');
    const nativeUpdate = await check();
    if (!nativeUpdate) {
      return { available: false, currentVersion };
    }

    return {
      available: true,
      currentVersion: nativeUpdate.currentVersion || currentVersion,
      update: {
        currentVersion: nativeUpdate.currentVersion || currentVersion,
        version: nativeUpdate.version,
        date: nativeUpdate.date,
        body: nativeUpdate.body || '',
        releaseUrl: `${GITHUB_RELEASES_URL}/tag/v${nativeUpdate.version.replace(/^v/i, '')}`,
        canInstallInApp: true,
        downloadAndInstall: async (onProgress) => {
          await nativeUpdate.downloadAndInstall((event) => {
            if (event.event === 'Started') {
              onProgress?.({ event: 'Started', contentLength: event.data.contentLength });
            } else if (event.event === 'Progress') {
              onProgress?.({ event: 'Progress', chunkLength: event.data.chunkLength });
            } else if (event.event === 'Finished') {
              onProgress?.({ event: 'Finished' });
            }
          });
        },
      },
    };
  }

  // 2. Web / Browser Preview fallback: read-only check against GitHub Releases API
  const resp = await fetch(GITHUB_LATEST_API_URL, {
    headers: { Accept: 'application/vnd.github+json' },
  });
  if (resp.status === 404) {
    // Repository has no published GitHub Release yet
    return { available: false, currentVersion };
  }
  if (!resp.ok) {
    throw new Error(`GitHub Releases API returned HTTP ${resp.status}`);
  }
  const data = (await resp.json()) as {
    tag_name?: string;
    published_at?: string;
    body?: string;
    html_url?: string;
  };
  const latestVersion = (data.tag_name || '').replace(/^v/i, '');
  if (!latestVersion || compareSemver(currentVersion, latestVersion) >= 0) {
    return { available: false, currentVersion };
  }

  return {
    available: true,
    currentVersion,
    update: {
      currentVersion,
      version: latestVersion,
      date: data.published_at,
      body: data.body || '',
      releaseUrl: data.html_url || GITHUB_RELEASES_URL,
      canInstallInApp: false,
      downloadAndInstall: async () => {
        window.open(data.html_url || GITHUB_RELEASES_URL, '_blank', 'noopener,noreferrer');
      },
    },
  };
}
