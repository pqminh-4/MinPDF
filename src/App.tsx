import React, { useCallback, useEffect, useState } from 'react';
import { UploadCloud } from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useUpdateStore } from '@/stores/useUpdateStore';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import {
  openPdfSourceAsTab,
  printActiveDocument,
  saveActiveTab,
} from '@/services/pdf/documentActions';
import { initFontRegistry } from '@/services/fonts/fontRegistryService';
import { ObsidianTitlebar } from '@/components/shell/ObsidianTitlebar';
import { FloatingModeToolbar } from '@/components/shell/FloatingModeToolbar';
import { FloatingZoomHud } from '@/components/shell/FloatingZoomHud';
import { CommandPalette } from '@/components/shell/CommandPalette';
import { WelcomeGlassHub } from '@/components/shell/WelcomeGlassHub';
import { LeftNavigationDock } from '@/components/docks/LeftNavigationDock';
import { RightInspectorDock } from '@/components/docks/RightInspectorDock';
import { SplitViewContainer } from '@/components/viewer/SplitViewContainer';
import { PresentationStage } from '@/components/viewer/PresentationStage';
import { PageOrganizerModal } from '@/components/organizer/PageOrganizerModal';
import { LayoutToolsModal } from '@/components/organizer/LayoutToolsModal';
import { MergeSplitStudioModal } from '@/components/organizer/MergeSplitStudioModal';
import { SignatureStudioModal } from '@/components/signature/SignatureStudioModal';
import { SecurityMetadataModal } from '@/components/security/SecurityMetadataModal';
import {
  PasswordUnlockModal,
  type PendingEncryptedPdf,
} from '@/components/security/PasswordUnlockModal';
import { OcrStudioModal } from '@/components/ocr/OcrStudioModal';
import { ConvertCompressModal } from '@/components/export/ConvertCompressModal';
import { UpdateCenterModal } from '@/components/shell/UpdateCenterModal';

export const App: React.FC = () => {
  const activeTab = useActiveTab();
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
    void initFontRegistry();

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
          const res = await openPdfSourceAsTab(src);
          if (!res.ok && res.needsPassword) setPendingPasswordPdf(src);
        } catch {
          // ignore unreadable or invalid path
        }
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
      window.removeEventListener('beforeunload', onBeforeUnload);
      unlistenDrop?.();
      unlistenExternalOpen?.();
      unlistenClose?.();
    };
  }, []);

  // Silent background Auto-Update check 3 seconds after Desktop app startup
  useEffect(() => {
    const bridge = getPlatformBridge();
    if (!bridge.isDesktop) return;
    const timer = window.setTimeout(() => {
      useUpdateStore.getState().checkForUpdates({ silent: true });
    }, 3000);
    return () => window.clearTimeout(timer);
  }, []);

  // Global keyboard shortcuts
  useEffect(() => {
    const onKeyDown = async (e: KeyboardEvent) => {
      const mod = e.ctrlKey || e.metaKey;
      const targetEl = e.target as HTMLElement | null;
      const targetTag = targetEl?.tagName;
      const isEditingInput =
        targetTag === 'INPUT' ||
        targetTag === 'TEXTAREA' ||
        targetTag === 'SELECT' ||
        Boolean(targetEl?.isContentEditable);

      if (e.key === 'F5' && activeTab && !isEditingInput) {
        e.preventDefault();
        setPresentationMode(true);
        return;
      }

      // Let PresentationStage manage its own Escape hierarchy (Grid -> Blank Screen -> Exit)
      if (presentationMode) return;

      if (mod && e.key.toLowerCase() === 'k') {
        e.preventDefault();
        setCommandPaletteOpen(true);
        return;
      }

      if (mod && e.key.toLowerCase() === 'o') {
        e.preventDefault();
        const files = await getPlatformBridge().openPdfDialog(true);
        for (const f of files) {
          const res = await openPdfSourceAsTab(f);
          if (!res.ok && res.needsPassword) setPendingPasswordPdf(f);
        }
        return;
      }

      if (mod && e.key.toLowerCase() === 's') {
        e.preventDefault();
        await saveActiveTab(e.shiftKey);
        return;
      }

      if (mod && e.key.toLowerCase() === 'f') {
        e.preventDefault();
        setRightDock(true, 'search');
        return;
      }

      if (mod && e.key.toLowerCase() === 'p' && activeTab) {
        e.preventDefault();
        await printActiveDocument(activeTab);
        return;
      }

      if (mod && e.key.toLowerCase() === 'w' && activeTab) {
        e.preventDefault();
        const st = useWorkspaceStore.getState();
        if (activeTab.isDirty) {
          const msg =
            st.language === 'vi'
              ? `Tài liệu "${activeTab.name}" có thay đổi chưa lưu. Đóng tab và bỏ qua thay đổi?`
              : `"${activeTab.name}" has unsaved changes. Close tab and discard changes?`;
          if (!(await getPlatformBridge().confirmDialog(msg, 'MinPDF'))) return;
        }
        closeTab(activeTab.id);
        return;
      }

      if (mod && e.key === 'Tab') {
        const st = useWorkspaceStore.getState();
        if (st.tabs.length > 1 && st.activeTabId) {
          e.preventDefault();
          const idx = st.tabs.findIndex((t) => t.id === st.activeTabId);
          const nextIdx = (idx + (e.shiftKey ? -1 : 1) + st.tabs.length) % st.tabs.length;
          setActiveTab(st.tabs[nextIdx].id);
        }
        return;
      }

      if (!isEditingInput && mod && e.key.toLowerCase() === 'z') {
        e.preventDefault();
        if (e.shiftKey) redo();
        else undo();
        return;
      }

      if (!isEditingInput && mod && e.key.toLowerCase() === 'y') {
        e.preventDefault();
        redo();
        return;
      }

      if (mod && (e.key === '=' || e.key === '+') && activeTab) {
        e.preventDefault();
        setZoom(activeTab.id, activeTab.zoom + 0.15);
        return;
      }

      if (mod && e.key === '-' && activeTab) {
        e.preventDefault();
        setZoom(activeTab.id, activeTab.zoom - 0.15);
        return;
      }

      if (mod && e.key === '0' && activeTab) {
        e.preventDefault();
        setZoom(activeTab.id, 1.0);
        return;
      }

      // Delete / Backspace removes the currently selected object on the PDF page
      if (!isEditingInput && (e.key === 'Delete' || e.key === 'Backspace') && activeTab) {
        const st = useWorkspaceStore.getState();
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
      }
    };

    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, [
    activeTab,
    closeTab,
    presentationMode,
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
      const res = await openPdfSourceAsTab({
        name: file.name,
        bytes,
        lastModified: file.lastModified,
      });
      if (!res.ok && res.needsPassword) {
        setPendingPasswordPdf({ name: file.name, bytes });
      }
    }
  };

  // Insert Image onto current page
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
        addImageItem({
          id: crypto.randomUUID(),
          pageNumber: activeTab.currentPage,
          dataUrl,
          mimeType: mime,
          rect: { x: 0.25, y: 0.25, width: 0.32, height: 0.22 },
          rotation: 0,
          opacity: 1,
        });
      };
      reader.readAsDataURL(file);
    };
    input.click();
  };

  const toneStyle = {
    cyan: 'border-[#22D3EE]/50 text-[#E2E8F0]',
    emerald: 'border-emerald-400/50 text-emerald-200',
    amber: 'border-amber-400/50 text-amber-200',
    rose: 'border-rose-400/50 text-rose-200',
  };

  return (
    <div
      className="obsidian-stage h-screen w-screen flex flex-col overflow-hidden text-[#E2E8F0]"
      onDragOver={(e) => e.preventDefault()}
      onDrop={handleWorkspaceDrop}
    >
      {/* Top Floating Titlebar + Multi-Tab Island */}
      {!presentationMode && (
        <ObsidianTitlebar onPasswordPrompt={setPendingPasswordPdf} />
      )}

      {/* Floating Mode & Context Tool Pill */}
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

      {/* True Fullscreen Presentation Slideshow Stage */}
      {presentationMode && activeTab && (
        <PresentationStage tab={activeTab} onExit={() => setPresentationMode(false)} />
      )}

      {/* Desktop Native Drag-Drop Overlay */}
      {desktopDragHover && (
        <div className="fixed inset-0 z-60 bg-[#05070D]/75 backdrop-blur-md flex items-center justify-center pointer-events-none animate-glass-in">
          <div className="glass-modal rounded-3xl px-10 py-8 border-2 border-dashed border-[#22D3EE] flex flex-col items-center gap-3">
            <UploadCloud className="w-10 h-10 text-[#22D3EE]" />
            <div className="text-base font-bold text-cyber-gradient">Drop PDF files to open</div>
          </div>
        </div>
      )}

      {/* Floating Glass Modals & Command Palette */}
      <CommandPalette
        onJumpToPage={handleJumpToPage}
        onPasswordPrompt={setPendingPasswordPdf}
      />
      <PageOrganizerModal />
      <LayoutToolsModal />
      <MergeSplitStudioModal />
      <SignatureStudioModal />
      <SecurityMetadataModal />
      <PasswordUnlockModal
        pending={pendingPasswordPdf}
        onClose={() => setPendingPasswordPdf(null)}
      />
      <OcrStudioModal />
      <ConvertCompressModal />
      <UpdateCenterModal />

      {/* Glass Toast Notifications */}
      <div className="fixed top-20 right-5 z-50 flex flex-col gap-2 pointer-events-none">
        {toasts.map((toast) => (
          <div
            key={toast.id}
            onClick={() => dismissToast(toast.id)}
            className={`glass-modal pointer-events-auto cursor-pointer px-4 py-2.5 rounded-2xl text-xs font-medium border animate-glass-in ${toneStyle[toast.tone]}`}
          >
            {toast.message}
          </div>
        ))}
      </div>
    </div>
  );
};

export default App;
