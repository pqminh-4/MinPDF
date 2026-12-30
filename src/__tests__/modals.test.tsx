// @vitest-environment jsdom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen, waitFor } from '@testing-library/react';
import { ConvertCompressModal } from '@/components/export/ConvertCompressModal';
import { PasswordUnlockModal } from '@/components/security/PasswordUnlockModal';
import { SettingsModal } from '@/components/shell/SettingsModal';
import { createEmptyEdits, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import type { OpenDocumentTab } from '@/types/pdf';

const compressMock = vi.fn(async (bytes: Uint8Array) => bytes.slice(0, Math.max(10, bytes.length - 50)));

vi.mock('@/services/platform/platformBridge', () => ({
  isTauriRuntime: () => false,
  getPlatformBridge: () => ({
    isDesktop: false,
    compressPdfNative: compressMock,
    savePdfAs: vi.fn(async () => ({ success: false, error: 'cancelled' })),
    saveBinaryFile: vi.fn(async () => false),
    inspectEncryption: vi.fn(async () => null),
    confirmDialog: vi.fn(async () => true),
  }),
}));

vi.mock('@/services/pdf/documentActions', async (importOriginal) => {
  const actual = await importOriginal<typeof import('@/services/pdf/documentActions')>();
  return {
    ...actual,
    openPdfSourceAsTab: vi.fn(async () => ({
      ok: false as const,
      needsPassword: true,
      error: 'Wrong password',
    })),
    reloadTabWithNewBytes: vi.fn(async () => {}),
  };
});

function makeTab(id: string, name: string, size: number): OpenDocumentTab {
  const bytes = new Uint8Array(size).fill(65);
  return {
    id,
    name,
    bytes,
    byteVersion: 1,
    pageCount: 1,
    currentPage: 1,
    zoom: 1,
    viewRotation: 0,
    isDirty: false,
    savedRevision: 0,
    currentRevision: 0,
    edits: createEmptyEdits(
      [{ uid: `${id}_p1`, sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 }],
      { fileSizeBytes: size },
      []
    ),
    undoStack: [],
    redoStack: [],
  };
}

describe('MinPDF Studio Modal Regression & Accessibility Suite', () => {
  beforeEach(() => {
    compressMock.mockClear();
    useWorkspaceStore.setState({
      language: 'vi',
      tabs: [],
      activeTabId: null,
      activeModal: null,
      paperTheme: 'original',
      viewLayout: 'continuous',
      defaultZoom: 1.15,
      autosaveEnabled: true,
      restoreSessionEnabled: true,
      toasts: [],
    });
  });

  afterEach(() => {
    cleanup();
  });

  it('isolates ConvertCompressModal compressed result when switching tabs (P0-05)', async () => {
    const tabA = makeTab('tab_a', 'DocA.pdf', 1000);
    const tabB = makeTab('tab_b', 'DocB.pdf', 2000);
    useWorkspaceStore.setState({
      tabs: [tabA, tabB],
      activeTabId: tabA.id,
      activeModal: 'convert',
    });

    const { rerender } = render(<ConvertCompressModal />);
    expect(screen.getByRole('dialog')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: /Bắt đầu nén PDF/i }));

    await waitFor(() => {
      expect(compressMock).toHaveBeenCalledTimes(1);
      expect(screen.getByRole('button', { name: /Áp dụng bản đã nén/i })).toBeTruthy();
    });

    // Switch active tab to Tab B -> compressed result from Tab A MUST NOT remain visible!
    act(() => {
      useWorkspaceStore.setState({ activeTabId: tabB.id });
    });
    rerender(<ConvertCompressModal />);

    await waitFor(() => {
      expect(screen.queryByRole('button', { name: /Áp dụng bản đã nén/i })).toBeNull();
    });
  });

  it('closes PasswordUnlockModal on Escape and resets password & error when pending file changes (P2-10)', async () => {
    const onClose = vi.fn();
    const pendingA = { name: 'SecretA.pdf', bytes: new Uint8Array([1, 2, 3]) };
    const pendingB = { name: 'SecretB.pdf', bytes: new Uint8Array([4, 5, 6]) };

    const { rerender } = render(<PasswordUnlockModal pending={pendingA} onClose={onClose} />);
    const dialog = screen.getByRole('dialog');
    expect(dialog.getAttribute('aria-modal')).toBe('true');

    const input = screen.getByPlaceholderText(/Nhập mật khẩu/i) as HTMLInputElement;
    fireEvent.change(input, { target: { value: 'wrong-pass' } });
    fireEvent.click(screen.getByRole('button', { name: /Mở khóa/i }));

    await waitFor(() => {
      expect(screen.getByText(/Mật khẩu không chính xác/i)).toBeTruthy();
    });

    // Switching to another pending encrypted PDF must clear both previous input and error message
    rerender(<PasswordUnlockModal pending={pendingB} onClose={onClose} />);
    await waitFor(() => {
      expect((screen.getByPlaceholderText(/Nhập mật khẩu/i) as HTMLInputElement).value).toBe('');
      expect(screen.queryByText(/Mật khẩu không chính xác/i)).toBeNull();
    });

    // Pressing Escape must invoke onClose
    fireEvent.keyDown(window, { key: 'Escape' });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it('updates and persists reading preferences through SettingsModal (P1-13, P3-07)', () => {
    useWorkspaceStore.setState({ activeModal: 'settings' });
    render(<SettingsModal />);

    const dialog = screen.getByRole('dialog');
    expect(dialog.getAttribute('aria-modal')).toBe('true');

    fireEvent.click(screen.getByRole('button', { name: /Sepia Ấm/i }));
    expect(useWorkspaceStore.getState().paperTheme).toBe('sepia');

    fireEvent.click(screen.getByRole('button', { name: /Hai trang/i }));
    expect(useWorkspaceStore.getState().viewLayout).toBe('spread');

    fireEvent.click(screen.getByRole('button', { name: /Hoàn tất/i }));
    expect(useWorkspaceStore.getState().activeModal).toBeNull();
  });
});
