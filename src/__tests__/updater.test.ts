import { describe, expect, it, beforeEach } from 'vitest';
import { compareSemver } from '@/services/updater/updaterService';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { buildLatestJson } from '../../scripts/release-github.mjs';

describe('MinPDF Signed Auto-Updater Logic', () => {
  beforeEach(() => {
    useUpdateStore.setState({
      status: 'idle',
      currentVersion: '1.1.1',
      availableVersion: null,
      releaseDate: null,
      releaseNotes: '',
      modalOpen: false,
      skippedVersion: null,
      errorMessage: null,
      activeHandle: null,
    });
  });

  it('compares SemVer 2.0.0 version strings and prereleases accurately', () => {
    expect(compareSemver('1.1.1', '1.1.2')).toBe(-1);
    expect(compareSemver('v1.1.9', '1.2.0')).toBe(-1);
    expect(compareSemver('1.2.0', 'v1.2.0')).toBe(0);
    expect(compareSemver('2.0.0', '1.9.9')).toBe(1);
    expect(compareSemver('1.1.2-beta.1', '1.1.2')).toBe(-1);
    expect(compareSemver('3.3.0-rc.1', '3.3.0')).toBe(-1);
    expect(compareSemver('3.3.0', '3.3.0-rc.1')).toBe(1);
    expect(compareSemver('3.3.0-alpha.2', '3.3.0-alpha.10')).toBe(-1);
    expect(compareSemver('3.3.0-alpha.1', '3.3.0-beta.1')).toBe(-1);
  });

  it('skips an available update version cleanly and dismisses the modal', () => {
    useUpdateStore.setState({
      status: 'available',
      availableVersion: '1.2.0',
      modalOpen: true,
    });

    useUpdateStore.getState().skipAvailableVersion();

    const next = useUpdateStore.getState();
    expect(next.skippedVersion).toBe('1.2.0');
    expect(next.status).toBe('idle');
    expect(next.modalOpen).toBe(false);
  });

  it('builds a valid Tauri v2 latest.json updater manifest', () => {
    const manifest = buildLatestJson({
      version: 'v1.1.2',
      notes: 'Tích hợp tự động cập nhật ký số Ed25519',
      pubDate: '2026-12-08T11:00:00Z',
      signature: 'dW50cnVzdGVkX3NpZ25hdHVyZQ==\n',
      repo: 'pqminh-4/MinPDF',
    });

    expect(manifest.version).toBe('1.1.2');
    expect(manifest.pub_date).toBe('2026-12-08T11:00:00Z');
    expect(manifest.platforms['windows-x86_64'].signature).toBe('dW50cnVzdGVkX3NpZ25hdHVyZQ==');
    expect(manifest.platforms['windows-x86_64'].url).toBe(
      'https://github.com/pqminh-4/MinPDF/releases/download/v1.1.2/MinPDF_1.1.2_x64-setup.exe'
    );
  });
});
