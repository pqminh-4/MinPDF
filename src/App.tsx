import React, { lazy, Suspense, useCallback, useEffect, useState } from 'react';
import { UploadCloud } from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  openPdfWithFeedback,
  printActiveDocument,
  saveActiveTab,
} from '@/services/pdf/documentActions';
import {
  loadSavedSessionState,
  saveAutosaveDraft,
  saveSessionState,
} from '@/services/storage/autosaveService';
import { initFontRegistry } from '@/services/fonts/fontRegistryService';
import { ObsidianTitlebar } from '@/components/shell/ObsidianTitlebar';
import { FloatingModeToolbar } from '@/components/shell/FloatingModeToolbar';
import { FloatingZoomHud } from '@/components/shell/FloatingZoomHud';
import { CommandPalette } from '@/components/shell/CommandPalette';
import { WelcomeGlassHub } from '@/components/shell/WelcomeGlassHub';
import { LeftNavigationDock } from '@/components/docks/LeftNavigationDock';
import { RightInspectorDock } from '@/components/docks/RightInspectorDock';
import { SplitViewContainer } from '@/components/viewer/SplitViewContainer';
import {
  PasswordUnlockModal,
  type PendingEncryptedPdf,
} from '@/components/security/PasswordUnlockModal';

// P2-05: Code-split heavy Studio Modals & Presentation Stage so startup bundle stays lean
const PresentationStage = lazy(() =>
  import('@/components/viewer/PresentationStage').then((m) => ({ default: m.PresentationStage }))
);
const PageOrganizerModal = lazy(() =>
  import('@/components/organizer/PageOrganizerModal').then((m) => ({
    default: m.PageOrganizerModal,
  }))
);
const LayoutToolsModal = lazy(() =>
  import('@/components/organizer/LayoutToolsModal').then((m) => ({ default: m.LayoutToolsModal }))
);
const MergeSplitStudioModal = lazy(() =>
  import('@/components/organizer/MergeSplitStudioModal').then((m) => ({
    default: m.MergeSplitStudioModal,
  }))
);
const SignatureStudioModal = lazy(() =>
  import('@/components/signature/SignatureStudioModal').then((m) => ({
    default: m.SignatureStudioModal,
  }))
);
const SecurityMetadataModal = lazy(() =>
  import('@/components/security/SecurityMetadataModal').then((m) => ({
    default: m.SecurityMetadataModal,
  }))
);
const OcrStudioModal = lazy(() =>
  import('@/components/ocr/OcrStudioModal').then((m) => ({ default: m.OcrStudioModal }))
);
const ConvertCompressModal = lazy(() =>
  import('@/components/export/ConvertCompressModal').then((m) => ({
    default: m.ConvertCompressModal,
  }))
);
const UpdateCenterModal = lazy(() =>
  import('@/components/shell/UpdateCenterModal').then((m) => ({ default: m.UpdateCenterModal }))
);
const ShortcutsModal = lazy(() =>
  import('@/components/shell/ShortcutsModal').then((m) => ({ default: m.ShortcutsModal }))
);
const SettingsModal = lazy(() =>
  import('@/components/shell/SettingsModal').then((m) => ({ default: m.SettingsModal }))
);
import {
  isEditableEventTarget,
  SINGLE_KEY_TOOL_MAP,
} from '@/services/shortcuts/shortcutRegistry';
import type { WorkspaceMode } from '@/types/pdf';

export const App: React.FC = () => {
  const activeTab = useActiveTab();
  const tabs = useWorkspaceStore((s) => s.tabs);
  const activeTabId = useWorkspaceStore((s) => s.activeTabId);
  const language = useWorkspaceStore((s) => s.language);
  const autosaveEnabled = useWorkspaceStore((s) => s.autosaveEnabled);
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const updateModalOpen = useUpdateStore((s) => s.modalOpen);
  const presentationMode = useWorkspaceStore((s) => s.presentationMode);
  const toasts = useWorkspaceStore((s) => s.toasts);
  const setPresentationMode = useWorkspaceStore((s) => s.setPresentationMode);
  const setCommandPaletteOpen = useWorkspaceStore((s) => s.setCommandPaletteOpen);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const setZoom = useWorkspaceStore((s) => s.setZoom);
  const undo = useWorkspaceStore((s) => s.undo);
  const redo = useWorkspaceStore((s) => s.redo);
  const addImageItem = useWorkspaceStore((s) => s.addImageItem);
  const dismissToast = useWorkspaceStore((s) => s.dismissToast);
  const closeTab = useWorkspaceStore((s) => s.closeTab);
  const setActiveTab = useWorkspaceStore((s) => s.setActiveTab);

  const [jumpRequest, setJumpRequest] = useState<{ page: number; nonce: number } | null>(null);
  const [pendingPasswordPdf, setPendingPasswordPdf] = useState<PendingEncryptedPdf | null>(null);
  const [desktopDragHover, setDesktopDragHover] = useState(false);

  const handleJumpToPage = useCallback((page: number) => {
    setJumpRequest({ page, nonce: Date.now() + Math.random() });
  }, []);

  // Load CLI startup PDFs + Native Tauri Desktop Drag-Drop + Close Protection
  useEffect(() => {
    const bridge = getPlatformBridge();
    // P0-06: Defer system font scan until idle so cold startup is never slowed
    const idleTimer = window.setTimeout(() => {
      void initFontRegistry();
    }, 650);

    // Browser beforeunload guard for dirty tabs (Desktop uses native onWindowCloseRequested)
    const onBeforeUnload = (e: BeforeUnloadEvent) => {
      const hasDirty = useWorkspaceStore.getState().tabs.some((t) => t.isDirty);
      if (hasDirty) {
        e.preventDefault();
        e.returnValue = '';
      }
    };
    if (!bridge.isDesktop) {
      window.addEventListener('beforeunload', onBeforeUnload);
    }

    let unlistenDrop: (() => void) | null = null;
    let unlistenExternalOpen: (() => void) | null = null;
    let unlistenClose: (() => void) | null = null;
    let disposed = false;

    const openPathsAsTabs = async (paths: string[]) => {
      for (const p of paths) {
        if (disposed) return;
        try {
          const src = await bridge.readPdfFromPath(p);
          await openPdfWithFeedback(src, setPendingPasswordPdf);
        } catch (err) {
          const st = useWorkspaceStore.getState();
          st.pushToast(
            `${st.language === 'vi' ? 'Không thể đọc tệp' : 'Unable to read file'}: ${err instanceof Error ? err.message : String(err)}`,
            'rose'
          );
        }
      }
    };

    const restorePreviousSession = async () => {
      const st = useWorkspaceStore.getState();
      if (!st.restoreSessionEnabled || st.tabs.length > 0) return;
      const saved = loadSavedSessionState();
      if (!saved || saved.tabs.length === 0) return;
      let restoredActiveId: string | null = null;
      for (const entry of saved.tabs) {
        if (disposed) return;
        try {
          const src = await bridge.readPdfFromPath(entry.filePath);
          const ok = await openPdfWithFeedback(src, setPendingPasswordPdf);
          if (ok) {
            const cur = useWorkspaceStore.getState();
            const opened = cur.tabs.find(
              (t) =>
                t.filePath &&
                t.filePath.replace(/^\\\\\?\\/, '').replace(/\\/g, '/').toLowerCase() ===
                  entry.filePath.replace(/^\\\\\?\\/, '').replace(/\\/g, '/').toLowerCase()
            );
            if (opened) {
              cur.setCurrentPage(opened.id, entry.currentPage);
              cur.setZoom(opened.id, entry.zoom);
              if (
                saved.activeFilePath &&
                entry.filePath.toLowerCase() === saved.activeFilePath.toLowerCase()
              ) {
                restoredActiveId = opened.id;
              }
            }
          }
        } catch {
          // Silently skip moved/deleted files during background session restore
        }
      }
      if (restoredActiveId) {
        useWorkspaceStore.getState().setActiveTab(restoredActiveId);
      }
    };

    if (bridge.isDesktop) {
      // Subscribe to single-instance forwarded files FIRST so no Explorer open event is missed,
      // then drain startup + queued CLI paths.
      bridge
        .onExternalOpenFiles((paths) => {
          void openPathsAsTabs(paths);
        })
        .then((fn) => {
          if (disposed) {
            fn();
          } else {
            unlistenExternalOpen = fn;
          }
          return bridge.getStartupFiles();
        })
        .then((paths) => {
          if (paths.length > 0) {
            void openPathsAsTabs(paths);
          } else {
            void restorePreviousSession();
          }
        })
        .catch(() => {});

      // Native Tauri v2 Drag & Drop listener (HTML5 onDrop is intercepted when dragDropEnabled=true)
      bridge
        .onDesktopDrop(
          (paths) => {
            void openPathsAsTabs(paths);
          },
          (hovering) => setDesktopDragHover(hovering)
        )
        .then((fn) => {
          if (disposed) fn();
          else unlistenDrop = fn;
        });

      bridge
        .onWindowCloseRequested(async () => {
          const state = useWorkspaceStore.getState();
          const dirtyTabs = state.tabs.filter((t) => t.isDirty);
          if (dirtyTabs.length === 0) return true;
          const msg =
            state.language === 'vi'
              ? `Có ${dirtyTabs.length} tài liệu chưa lưu thay đổi. Bạn có chắc chắn muốn thoát MinPDF?`
              : `You have ${dirtyTabs.length} unsaved document(s). Are you sure you want to close MinPDF?`;
          return await bridge.confirmDialog(msg, 'MinPDF');
        })
        .then((fn) => {
          if (disposed) fn();
          else unlistenClose = fn;
        });
    }

    return () => {
      disposed = true;
      window.clearTimeout(idleTimer);
      window.removeEventListener('beforeunload', onBeforeUnload);
      unlistenDrop?.();
      unlistenExternalOpen?.();
      unlistenClose?.();
    };
  }, []);

  // P1-13: Persist open session tabs + page/zoom state (debounced)
  const sessionFingerprint = tabs
    .map((t) => `${t.filePath || ''}:${t.currentPage}:${t.zoom}`)
    .join('|');
  useEffect(() => {
    const timer = window.setTimeout(() => {
      const st = useWorkspaceStore.getState();
      if (st.restoreSessionEnabled) {
        saveSessionState(st.tabs, st.activeTabId);
      }
    }, 800);
    return () => window.clearTimeout(timer);
  }, [activeTabId, sessionFingerprint]);

  // P1-13: Debounced IndexedDB autosave draft for dirty active tab (crash recovery)
  const activeRevision = activeTab?.currentRevision ?? 0;
  const activeDirty = Boolean(activeTab?.isDirty);
  useEffect(() => {
    if (!autosaveEnabled || !activeTab || !activeDirty) return;
    const targetTab = activeTab;
    const timer = window.setTimeout(() => {
      void saveAutosaveDraft(targetTab, targetTab.edits);
    }, 2800);
    return () => window.clearTimeout(timer);
  }, [activeDirty, activeRevision, activeTab, autosaveEnabled]);

  // Silent background Auto-Update check 3 seconds after Desktop app startup
  useEffect(() => {
    const bridge = getPlatformBridge();
    if (!bridge.isDesktop) return;
    const timer = window.setTimeout(() => {
      useUpdateStore.getState().checkForUpdates({ silent: true });
    }, 3000);
    return () => window.clearTimeout(timer);
  }, []);

  // Global keyboard shortcuts (single-source registry + IME/modal/input-safe guards)
  useEffect(() => {
    const MODE_BY_DIGIT: Record<string, WorkspaceMode> = {
      Digit1: 'view',
      Digit2: 'annotate',
      Digit3: 'edit',
      Digit4: 'organize',
      Digit5: 'forms',
      Digit6: 'security',
    };

    const onKeyDown = async (e: KeyboardEvent) => {
      if (e.isComposing) return;

      const mod = e.ctrlKey || e.metaKey;
      const keyLower = e.key.toLowerCase();
      const isEditingInput = isEditableEventTarget(e.target);
      const st = useWorkspaceStore.getState();
      const updateState = useUpdateStore.getState();
      const currentTab = st.tabs.find((tab) => tab.id === st.activeTabId) || null;

      if (e.key === 'F5' && currentTab && !isEditingInput) {
        e.preventDefault();
        setPresentationMode(true);
        return;
      }

      // Let PresentationStage manage its own Escape & slide navigation hierarchy
      if (st.presentationMode) return;

      // Smart Escape hierarchy: Modal -> Update Center -> Command Palette -> Deselect -> Select tool
      if (e.key === 'Escape') {
        if (st.activeModal !== null) {
          e.preventDefault();
          st.setActiveModal(null);
          return;
        }
        if (updateState.modalOpen) {
          const isBusy =
            updateState.status === 'checking' ||
            updateState.status === 'downloading' ||
            updateState.status === 'installing';
          if (!isBusy) {
            e.preventDefault();
            updateState.closeUpdateModal();
          }
          return;
        }
        if (st.commandPaletteOpen) {
          e.preventDefault();
          st.setCommandPaletteOpen(false);
          return;
        }
        // Leave text-edit box Escape handling to PageInteractiveLayer (commits & exits)
        if (isEditingInput || st.selectedTextEditId) return;

        if (
          st.selectedAnnotationId ||
          st.selectedImageId ||
          st.selectedSignatureId ||
          st.selectedFormFieldId
        ) {
          e.preventDefault();
          st.clearSelection();
          return;
        }
        if (currentTab && st.activeTool !== 'select') {
          e.preventDefault();
          st.setActiveTool('select');
        }
        return;
      }

      // Keyboard Shortcuts Cheat Sheet: Ctrl+/ or ? (outside inputs/modals)
      if (mod && (e.key === '/' || e.key === '?' || e.code === 'Slash')) {
        e.preventDefault();
        st.setActiveModal(st.activeModal === 'shortcuts' ? null : 'shortcuts');
        return;
      }
      if (
        !mod &&
        !e.altKey &&
        !isEditingInput &&
        e.key === '?' &&
        !st.commandPaletteOpen &&
        !updateState.modalOpen
      ) {
        e.preventDefault();
        st.setActiveModal(st.activeModal === 'shortcuts' ? null : 'shortcuts');
        return;
      }

      // Settings modal: Ctrl+,
      if (mod && !e.shiftKey && !e.altKey && (e.key === ',' || e.code === 'Comma')) {
        e.preventDefault();
        st.setActiveModal(st.activeModal === 'settings' ? null : 'settings');
        return;
      }

      // Command Palette: Ctrl+K
      if (mod && keyLower === 'k') {
        e.preventDefault();
        setCommandPaletteOpen(!st.commandPaletteOpen);
        return;
      }

      // Go to Page via Command Palette: Ctrl+G
      if (mod && keyLower === 'g' && currentTab) {
        e.preventDefault();
        window.dispatchEvent(
          new CustomEvent('minpdf-open-command-palette', { detail: { initialQuery: ':' } })
        );
        return;
      }

      // Open PDF: Ctrl+O
      if (mod && keyLower === 'o') {
        e.preventDefault();
        const files = await getPlatformBridge().openPdfDialog(true);
        for (const f of files) {
          await openPdfWithFeedback(f, setPendingPasswordPdf);
        }
        return;
      }

      // Save / Save As: Ctrl+S / Ctrl+Shift+S
      if (mod && keyLower === 's') {
        e.preventDefault();
        await saveActiveTab(e.shiftKey);
        return;
      }

      // Search: Ctrl+F (opens search dock + focuses search input)
      if (mod && keyLower === 'f') {
        e.preventDefault();
        setRightDock(true, 'search');
        window.setTimeout(() => {
          window.dispatchEvent(new CustomEvent('minpdf-focus-search'));
        }, 40);
        return;
      }

      // Cycle Search Results: F3 / Shift+F3
      if (e.key === 'F3' && currentTab && st.searchMatches.length > 0) {
        e.preventDefault();
        const len = st.searchMatches.length;
        const nextIdx = (st.activeSearchMatchIndex + (e.shiftKey ? -1 : 1) + len) % len;
        st.setActiveSearchMatchIndex(nextIdx);
        handleJumpToPage(st.searchMatches[nextIdx].pageNumber);
        return;
      }

      // Print: Ctrl+P
      if (mod && keyLower === 'p' && currentTab) {
        e.preventDefault();
        await printActiveDocument(currentTab);
        return;
      }

      // Close Tab: Ctrl+W
      if (mod && keyLower === 'w' && currentTab) {
        e.preventDefault();
        if (currentTab.isDirty) {
          const msg =
            st.language === 'vi'
              ? `Tài liệu "${currentTab.name}" có thay đổi chưa lưu. Đóng tab và bỏ qua thay đổi?`
              : `"${currentTab.name}" has unsaved changes. Close tab and discard changes?`;
          if (!(await getPlatformBridge().confirmDialog(msg, 'MinPDF'))) return;
        }
        closeTab(currentTab.id);
        return;
      }

      // Cycle Tabs: Ctrl+Tab / Ctrl+Shift+Tab
      if (mod && e.key === 'Tab') {
        if (st.tabs.length > 1 && st.activeTabId) {
          e.preventDefault();
          const idx = st.tabs.findIndex((t) => t.id === st.activeTabId);
          const nextIdx = (idx + (e.shiftKey ? -1 : 1) + st.tabs.length) % st.tabs.length;
          setActiveTab(st.tabs[nextIdx].id);
        }
        return;
      }

      // Jump to Tab 1..9: Ctrl+1 .. Ctrl+9
      if (mod && !e.shiftKey && !e.altKey && /^Digit[1-9]$/.test(e.code)) {
        const tabIdx = Number(e.code.replace('Digit', '')) - 1;
        if (st.tabs[tabIdx]) {
          e.preventDefault();
          setActiveTab(st.tabs[tabIdx].id);
        }
        return;
      }

      // Fit Width / Fit Page: Ctrl+Shift+1 / Ctrl+Shift+2
      if (mod && e.shiftKey && currentTab && (e.code === 'Digit1' || e.code === 'Digit2')) {
        e.preventDefault();
        window.dispatchEvent(
          new CustomEvent('minpdf-fit-zoom', {
            detail: { tabId: currentTab.id, fit: e.code === 'Digit1' ? 'width' : 'page' },
          })
        );
        return;
      }

      // Rotate View Left / Right: Ctrl+Shift+L / Ctrl+Shift+R
      if (mod && e.shiftKey && currentTab && (keyLower === 'l' || keyLower === 'r')) {
        e.preventDefault();
        st.rotateView(currentTab.id, keyLower === 'l' ? -90 : 90);
        return;
      }

      // Toggle Smart Obsidian Dark Paper: Ctrl+Shift+D
      if (mod && e.shiftKey && currentTab && keyLower === 'd') {
        e.preventDefault();
        const nextTheme = st.paperTheme === 'obsidian' ? 'original' : 'obsidian';
        st.setPaperTheme(nextTheme);
        st.pushToast(
          nextTheme === 'obsidian'
            ? st.language === 'vi'
              ? 'Chế độ giấy: Obsidian Tối'
              : 'Paper Theme: Obsidian Dark'
            : st.language === 'vi'
            ? 'Chế độ giấy: Gốc (Sáng)'
            : 'Paper Theme: Original Light',
          'cyan'
        );
        return;
      }

      // Toggle Split View: Ctrl+\
      if (mod && currentTab && (e.code === 'Backslash' || e.key === '\\')) {
        e.preventDefault();
        st.toggleSplitView();
        return;
      }

      // Toggle Left / Right Drawers: Ctrl+B / Ctrl+I (outside inputs)
      if (!isEditingInput && mod && !e.shiftKey && currentTab && keyLower === 'b') {
        e.preventDefault();
        st.setLeftDock(!st.leftDockOpen);
        return;
      }
      if (!isEditingInput && mod && !e.shiftKey && currentTab && keyLower === 'i') {
        e.preventDefault();
        st.setRightDock(!st.rightDockOpen);
        return;
      }

      // Duplicate selected text box: Ctrl+D
      if (!isEditingInput && mod && !e.shiftKey && currentTab && keyLower === 'd') {
        const selectedText = currentTab.edits.textEdits.find(
          (item) => item.id === st.selectedTextEditId
        );
        if (selectedText) {
          e.preventDefault();
          st.addTextEdit({
            ...selectedText,
            id: crypto.randomUUID(),
            isReplacement: false,
            rect: {
              ...selectedText.rect,
              x: Math.min(0.72, selectedText.rect.x + 0.03),
              y: Math.min(0.88, selectedText.rect.y + 0.03),
            },
          });
          return;
        }
      }

      // Undo / Redo: Ctrl+Z / Ctrl+Shift+Z / Ctrl+Y
      if (!isEditingInput && mod && keyLower === 'z') {
        e.preventDefault();
        if (e.shiftKey) redo();
        else undo();
        return;
      }
      if (!isEditingInput && mod && keyLower === 'y') {
        e.preventDefault();
        redo();
        return;
      }

      // Zoom In / Out / Reset: Ctrl++ / Ctrl+- / Ctrl+0
      if (mod && (e.key === '=' || e.key === '+') && currentTab) {
        e.preventDefault();
        setZoom(currentTab.id, currentTab.zoom + 0.15);
        return;
      }
      if (mod && e.key === '-' && currentTab) {
        e.preventDefault();
        setZoom(currentTab.id, currentTab.zoom - 0.15);
        return;
      }
      if (mod && e.key === '0' && currentTab) {
        e.preventDefault();
        setZoom(currentTab.id, 1.0);
        return;
      }

      // Alt+1..6: Switch Workspace Modes
      if (!mod && e.altKey && !e.shiftKey && currentTab && MODE_BY_DIGIT[e.code]) {
        e.preventDefault();
        st.setMode(MODE_BY_DIGIT[e.code]);
        return;
      }

      // Alt+<Letter>: Quick Studio Modals & Quick Bookmark
      if (!mod && e.altKey && !e.shiftKey && !isEditingInput) {
        if (keyLower === 'm') {
          e.preventDefault();
          st.setActiveModal('mergeSplit');
          return;
        }
        if (currentTab) {
          if (keyLower === 'o') {
            e.preventDefault();
            st.setActiveModal('organizer');
            return;
          }
          if (keyLower === 'w') {
            e.preventDefault();
            st.setActiveModal('layout');
            return;
          }
          if (keyLower === 's') {
            e.preventDefault();
            st.setActiveModal('signature');
            return;
          }
          if (keyLower === 'r') {
            e.preventDefault();
            st.setActiveModal('ocr');
            return;
          }
          if (keyLower === 'c') {
            e.preventDefault();
            st.setActiveModal('convert');
            return;
          }
          if (keyLower === 'p') {
            e.preventDefault();
            st.setActiveModal('security');
            return;
          }
          if (keyLower === 'd') {
            e.preventDefault();
            const label =
              st.language === 'vi'
                ? `Trang ${currentTab.currentPage}`
                : `Page ${currentTab.currentPage}`;
            st.addBookmark(label, currentTab.currentPage);
            st.pushToast(
              st.language === 'vi'
                ? `Đã thêm dấu trang: ${label}`
                : `Bookmarked ${label}`,
              'emerald'
            );
            return;
          }
        }
      }

      // Guard single-key navigation, deletion, and tool shortcuts against inputs & open overlays
      const hasOpenOverlay = Boolean(
        st.activeModal || st.commandPaletteOpen || updateState.modalOpen
      );
      if (isEditingInput || hasOpenOverlay || !currentTab || mod || e.altKey) return;

      const totalPages =
        currentTab.edits.pages.filter((p) => !p.deleted).length || currentTab.pageCount;

      // Page Navigation: [, ], PageUp, PageDown, Home, End
      if (e.key === '[' || e.key === 'PageUp') {
        e.preventDefault();
        handleJumpToPage(Math.max(1, currentTab.currentPage - 1));
        return;
      }
      if (e.key === ']' || e.key === 'PageDown') {
        e.preventDefault();
        handleJumpToPage(Math.min(totalPages, currentTab.currentPage + 1));
        return;
      }
      if (e.key === 'Home') {
        e.preventDefault();
        handleJumpToPage(1);
        return;
      }
      if (e.key === 'End') {
        e.preventDefault();
        handleJumpToPage(totalPages);
        return;
      }

      // Delete / Backspace removes the currently selected object on the PDF page
      if (e.key === 'Delete' || e.key === 'Backspace') {
        if (st.selectedAnnotationId) {
          e.preventDefault();
          st.deleteAnnotation(st.selectedAnnotationId);
        } else if (st.selectedTextEditId) {
          e.preventDefault();
          st.deleteTextEdit(st.selectedTextEditId);
        } else if (st.selectedImageId) {
          e.preventDefault();
          st.deleteImageItem(st.selectedImageId);
        } else if (st.selectedSignatureId) {
          e.preventDefault();
          st.deletePlacedSignature(st.selectedSignatureId);
        } else if (st.selectedFormFieldId) {
          e.preventDefault();
          st.deleteFormField(st.selectedFormFieldId);
        }
        return;
      }

      // Single-key Studio Tools (V, H, Z, M, U, P, E, T, X, R, O, A, L, N, S, C, D)
      if (!e.shiftKey && SINGLE_KEY_TOOL_MAP[keyLower]) {
        e.preventDefault();
        const binding = SINGLE_KEY_TOOL_MAP[keyLower];
        if (binding.mode && st.mode !== binding.mode) {
          st.setMode(binding.mode);
        }
        st.setActiveTool(binding.tool);
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    closeTab,
    handleJumpToPage,
    redo,
    setActiveTab,
    setCommandPaletteOpen,
    setPresentationMode,
    setRightDock,
    setZoom,
    undo,
  ]);

  // Global HTML5 drag-and-drop PDF opening (Web / PWA)
  const handleWorkspaceDrop = async (e: React.DragEvent) => {
    e.preventDefault();
    const files = Array.from(e.dataTransfer.files).filter((f) =>
      f.name.toLowerCase().endsWith('.pdf')
    );
    for (const file of files) {
      const bytes = new Uint8Array(await file.arrayBuffer());
      await openPdfWithFeedback(
        {
          name: file.name,
          bytes,
          lastModified: file.lastModified,
        },
        setPendingPasswordPdf
      );
    }
  };

  // Insert Image onto current page preserving natural aspect ratio (`P2-09`)
  const handleInsertImageRequest = () => {
    if (!activeTab) return;
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'image/png,image/jpeg,image/webp';
    input.onchange = () => {
      const file = input.files?.[0];
      if (!file) return;
      const reader = new FileReader();
      reader.onload = () => {
        const dataUrl = String(reader.result || '');
        const mime = (
          file.type === 'image/png'
            ? 'image/png'
            : file.type === 'image/webp'
            ? 'image/webp'
            : 'image/jpeg'
        ) as 'image/png' | 'image/jpeg' | 'image/webp';

        const activePages = activeTab.edits.pages.filter((p) => !p.deleted);
        const pageDesc = activePages[activeTab.currentPage - 1];
        const pageW = pageDesc?.widthPt || 595;
        const pageH = pageDesc?.heightPt || 842;

        const commitImage = (natW: number, natH: number) => {
          const targetWidthNorm = 0.34;
          const aspect = natW > 0 && natH > 0 ? natH / natW : 0.7;
          let heightNorm = (targetWidthNorm * pageW * aspect) / pageH;
          let widthNorm = targetWidthNorm;
          if (heightNorm > 0.45) {
            const scale = 0.45 / heightNorm;
            heightNorm = 0.45;
            widthNorm = Math.max(0.08, widthNorm * scale);
          }
          addImageItem({
            id: crypto.randomUUID(),
            pageNumber: activeTab.currentPage,
            dataUrl,
            mimeType: mime,
            rect: {
              x: Math.max(0.05, (1 - widthNorm) / 2),
              y: Math.max(0.08, (1 - heightNorm) / 2),
              width: widthNorm,
              height: Math.max(0.06, heightNorm),
            },
            rotation: 0,
            opacity: 1,
          });
        };

        const imgProbe = new Image();
        imgProbe.onload = () => commitImage(imgProbe.naturalWidth, imgProbe.naturalHeight);
        imgProbe.onerror = () => commitImage(400, 300);
        imgProbe.src = dataUrl;
      };
      reader.readAsDataURL(file);
    };
    input.click();
  };

  const toneDot = {
    cyan: 'bg-[var(--accent-primary)]',
    emerald: 'bg-emerald-500',
    amber: 'bg-amber-500',
    rose: 'bg-rose-500',
  };

  return (
    <div
      className="obsidian-stage h-screen w-screen flex flex-col overflow-hidden text-[var(--chrome-platinum)]"
      onDragOver={(e) => e.preventDefault()}
      onDrop={handleWorkspaceDrop}
    >
      {/* Tier 1: Seamless Edge-to-Edge Translucent Header + Integrated Tabs & Modes */}
      {!presentationMode && (
        <ObsidianTitlebar onPasswordPrompt={setPendingPasswordPdf} />
      )}

      {/* Tier 2: Featherlight Floating Contextual Tool Dock */}
      {!presentationMode && activeTab && (
        <FloatingModeToolbar onInsertImageRequest={handleInsertImageRequest} />
      )}

      {/* Main Content Stage */}
      {!activeTab ? (
        <WelcomeGlassHub onPasswordPrompt={setPendingPasswordPdf} />
      ) : (
        <main className="relative z-10 flex-1 flex min-h-0 overflow-hidden">
          {!presentationMode && <LeftNavigationDock onJumpToPage={handleJumpToPage} />}
          <SplitViewContainer
            primaryTab={activeTab}
            jumpRequest={jumpRequest}
            onJumpToPage={handleJumpToPage}
          />
          {!presentationMode && <RightInspectorDock onJumpToPage={handleJumpToPage} />}
        </main>
      )}

      {/* Floating Bottom Zoom & Paper Theme HUD Capsule */}
      {activeTab && !presentationMode && <FloatingZoomHud onJumpToPage={handleJumpToPage} />}

      {/* True Fullscreen Presentation Slideshow Stage (Lazy-loaded) */}
      {presentationMode && activeTab && (
        <Suspense fallback={null}>
          <PresentationStage tab={activeTab} onExit={() => setPresentationMode(false)} />
        </Suspense>
      )}

      {/* Desktop Native Drag-Drop Overlay */}
      {desktopDragHover && (
        <div className="fixed inset-0 z-60 bg-black/55 backdrop-blur-md flex items-center justify-center pointer-events-none animate-glass-in">
          <div className="obsidian-drop-portal glass-modal rounded-[24px] px-12 py-10 flex flex-col items-center gap-3.5" data-drag-over="true">
            <div className="w-14 h-14 rounded-2xl bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] flex items-center justify-center">
              <UploadCloud className="w-7 h-7 text-[var(--accent-primary-soft)]" />
            </div>
            <div className="text-base font-semibold text-[var(--chrome-platinum)]">
              {language === 'vi' ? 'Thả tệp PDF để mở ngay' : 'Drop PDF files to open'}
            </div>
            <div className="text-xs text-[var(--chrome-secondary)]">
              {language === 'vi'
                ? 'MinPDF Studio • Mở tức thì 100% cục bộ'
                : 'MinPDF Studio • Instant Local Load'}
            </div>
          </div>
        </div>
      )}

      {/* Floating Glass Modals & Command Palette (Lazy-loaded on demand) */}
      <CommandPalette
        onJumpToPage={handleJumpToPage}
        onPasswordPrompt={setPendingPasswordPdf}
      />
      <PasswordUnlockModal
        pending={pendingPasswordPdf}
        onClose={() => setPendingPasswordPdf(null)}
      />
      <Suspense fallback={null}>
        {activeModal === 'organizer' && <PageOrganizerModal />}
        {activeModal === 'layout' && <LayoutToolsModal />}
        {activeModal === 'mergeSplit' && <MergeSplitStudioModal />}
        {activeModal === 'signature' && <SignatureStudioModal />}
        {activeModal === 'security' && <SecurityMetadataModal />}
        {activeModal === 'ocr' && <OcrStudioModal />}
        {activeModal === 'convert' && <ConvertCompressModal />}
        {activeModal === 'shortcuts' && <ShortcutsModal />}
        {activeModal === 'settings' && <SettingsModal />}
        {updateModalOpen && <UpdateCenterModal />}
      </Suspense>

      {/* Studio Toast Notifications */}
      <div className="fixed top-14 right-4 z-50 flex flex-col gap-2 pointer-events-none">
        {toasts.map((toast) => (
          <div
            key={toast.id}
            onClick={() => dismissToast(toast.id)}
            className="glass-modal pointer-events-auto cursor-pointer px-3.5 py-2 rounded-xl text-xs font-medium text-[var(--chrome-platinum)] flex items-center gap-2.5 animate-glass-in"
          >
            <span className={`w-2 h-2 rounded-full shrink-0 ${toneDot[toast.tone]}`} />
            <span>{toast.message}</span>
          </div>
        ))}
      </div>
    </div>
  );
};

export default App;
