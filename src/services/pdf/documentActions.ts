import { PDFDocument } from '@cantoo/pdf-lib';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import {
  extractNativeAnnotations,
  extractNativeBookmarks,
  extractPageDescriptors,
  loadPdfDocument,
} from './pdfRenderService';
import { serializeEditedPdf } from './pdfSerializer';
import { generateInteractiveSamplePdf } from './samplePdfGenerator';
import {
  getPlatformBridge,
  type NativeInteractiveAnnotationDto,
  type OpenedPdfSource,
} from '@/services/platform/platformBridge';
import {
  createEmptyEdits,
  registerTabCloseListener,
  useWorkspaceStore,
} from '@/stores/useWorkspaceStore';
import {
  clearAutosaveDraft,
  loadAutosaveDraft,
} from '@/services/storage/autosaveService';
import type { AnnotationKind, OpenDocumentTab, PageDescriptor, PdfAnnotation } from '@/types/pdf';
import { translations } from '@/i18n/translations';

/** In-memory cache of active PDFDocumentProxy instances keyed by `${tab.id}:${tab.byteVersion}` */
const proxyCache = new Map<string, PDFDocumentProxy>();

export function evictTabProxy(tabId: string, keepKey?: string) {
  for (const [k, oldDoc] of proxyCache.entries()) {
    if (k.startsWith(`${tabId}:`) && k !== keepKey) {
      oldDoc.destroy().catch(() => {});
      proxyCache.delete(k);
    }
  }
}

// Automatically destroy cached PDFDocumentProxy whenever any tab closes
registerTabCloseListener((tabId) => evictTabProxy(tabId));

export async function getOrLoadPdfProxy(tab: OpenDocumentTab): Promise<PDFDocumentProxy> {
  const key = `${tab.id}:${tab.byteVersion}`;
  const cached = proxyCache.get(key);
  if (cached) return cached;

  const doc = await loadPdfDocument(tab.bytes, tab.password);
  evictTabProxy(tab.id, key);
  proxyCache.set(key, doc);
  return doc;
}

function normalizeComparablePath(filePath: string): string {
  return filePath.replace(/^\\\\\?\\/, '').replace(/\\/g, '/').toLowerCase();
}

function mapNativeAnnotations(
  items: NativeInteractiveAnnotationDto[],
  pages: PageDescriptor[]
): PdfAnnotation[] {
  const mapped: PdfAnnotation[] = [];
  for (const item of items) {
    let kind: AnnotationKind | null;
    let measureKind: PdfAnnotation['measureKind'];
    switch (item.kind) {
      case 'highlight':
      case 'underline':
      case 'squiggly':
      case 'ink':
      case 'rect':
      case 'ellipse':
      case 'arrow':
      case 'line':
      case 'note':
      case 'stamp':
        kind = item.kind;
        break;
      case 'strikeout':
        kind = 'strikethrough';
        break;
      case 'freetext':
        kind = 'note';
        break;
      case 'measure_distance':
        kind = 'measurement';
        measureKind = 'distance';
        break;
      case 'measure_perimeter':
        kind = 'measurement';
        measureKind = 'perimeter';
        break;
      case 'measure_area':
        kind = 'measurement';
        measureKind = 'area';
        break;
      default:
        kind = null;
    }
    if (!kind) continue;

    const pageDesc = pages[item.pageNumber - 1];
    const toRect = (r: [number, number, number, number]) => ({
      x: r[0],
      y: r[1],
      width: r[2],
      height: r[3],
    });
    const rect = item.rect ? toRect(item.rect) : undefined;
    const rects =
      item.quadRects && item.quadRects.length > 0
        ? item.quadRects.map(toRect)
        : rect &&
          (kind === 'highlight' ||
            kind === 'underline' ||
            kind === 'strikethrough' ||
            kind === 'squiggly')
        ? [rect]
        : undefined;
    const points =
      item.points && item.points.length > 0
        ? item.points.map(([x, y]) => ({ x, y }))
        : undefined;

    mapped.push({
      id: item.id || `native_${item.pageNumber}_${item.nativeObjNum ?? crypto.randomUUID()}`,
      pageNumber: item.pageNumber,
      pageUid: pageDesc?.uid,
      kind,
      measureKind,
      color: item.colorHex || '#D4933E',
      fillColor: item.fillColorHex || undefined,
      opacity: item.opacity ?? 0.85,
      strokeWidth: item.strokeWidth ?? 2,
      rect,
      rects,
      points,
      text: item.text || '',
      author: item.author || 'PDF Author',
      createdAt: item.createdAt || new Date().toISOString(),
      replies: (item.replies || []).map((r) => ({
        id: r.id,
        author: r.author || 'Reviewer',
        content: r.text,
        createdAt: r.createdAt || new Date().toISOString(),
      })),
      isNativeImported: true,
      nativeObjNum: item.nativeObjNum ?? undefined,
    });
  }
  return mapped;
}

export async function openPdfSourceAsTab(
  source: OpenedPdfSource,
  password?: string
): Promise<{ ok: true; tabId: string } | { ok: false; needsPassword: boolean; error: string }> {
  // If this exact file path is already open in a tab, focus that existing tab instead of duplicating
  if (source.filePath) {
    const targetNorm = normalizeComparablePath(source.filePath);
    const store = useWorkspaceStore.getState();
    const existing = store.tabs.find(
      (t) => t.filePath && normalizeComparablePath(t.filePath) === targetNorm
    );
    if (existing) {
      store.setActiveTab(existing.id);
      return { ok: true, tabId: existing.id };
    }
  }

  const bridge = getPlatformBridge();
  try {
    const doc = await loadPdfDocument(source.bytes, password);
    const [pages, bookmarks, metadata, encInfo, rustAnnotations] = await Promise.all([
      extractPageDescriptors(doc),
      extractNativeBookmarks(doc),
      bridge.readMetadata(source.bytes, password).catch(() => null),
      bridge.isDesktop ? bridge.inspectEncryption(source.bytes).catch(() => null) : Promise.resolve(null),
      bridge.isDesktop
        ? bridge.readAnnotationsNative(source.bytes, password).catch(() => null)
        : Promise.resolve(null),
    ]);
    const nativeAnnotations =
      rustAnnotations !== null
        ? mapNativeAnnotations(rustAnnotations, pages)
        : await extractNativeAnnotations(doc, pages);

    const tabId = crypto.randomUUID();
    const edits = createEmptyEdits(
      pages,
      {
        ...(metadata || {}),
        isEncrypted: encInfo ? encInfo.isEncrypted : metadata?.isEncrypted ?? Boolean(password),
        fileSizeBytes: source.bytes.byteLength,
      },
      bookmarks
    );
    edits.annotations = nativeAnnotations;

    const initialZoom = useWorkspaceStore.getState().defaultZoom || 1.15;
    const tab: OpenDocumentTab = {
      id: tabId,
      name: source.name,
      filePath: source.filePath,
      fileHandle: source.fileHandle,
      bytes: source.bytes,
      byteVersion: 1,
      pageCount: pages.length,
      currentPage: 1,
      zoom: initialZoom,
      viewRotation: 0,
      isDirty: false,
      savedRevision: 0,
      currentRevision: 0,
      diskLastModified: source.lastModified,
      password,
      edits,
      undoStack: [],
      redoStack: [],
    };
    proxyCache.set(`${tabId}:1`, doc);
    useWorkspaceStore.getState().openDocumentTab(tab);

    // P1-13: Offer crash-recovery draft restore if a newer autosave draft exists in IndexedDB
    const stNow = useWorkspaceStore.getState();
    if (stNow.autosaveEnabled) {
      void loadAutosaveDraft(tab).then(async (draft) => {
        if (!draft) return;
        const fileMtime = source.lastModified ?? 0;
        if (draft.savedAt <= fileMtime) {
          await clearAutosaveDraft(tab);
          return;
        }
        const savedAtLabel = new Date(draft.savedAt).toLocaleString(
          stNow.language === 'vi' ? 'vi-VN' : 'en-US'
        );
        const promptMsg =
          stNow.language === 'vi'
            ? `Tìm thấy bản nháp chỉnh sửa chưa lưu cho "${tab.name}" (lúc ${savedAtLabel}).\n\nBạn có muốn khôi phục các chỉnh sửa này không?`
            : `Found an unsaved recovery draft for "${tab.name}" (from ${savedAtLabel}).\n\nWould you like to restore these edits?`;
        const restore = await bridge.confirmDialog(promptMsg, 'MinPDF');
        if (restore) {
          useWorkspaceStore.getState().restoreTabEditsFromDraft(tabId, draft.edits);
          useWorkspaceStore
            .getState()
            .pushToast(
              stNow.language === 'vi'
                ? 'Đã khôi phục bản nháp chỉnh sửa'
                : 'Restored autosave recovery draft',
              'emerald'
            );
        } else {
          await clearAutosaveDraft(tab);
        }
      });
    }

    return { ok: true, tabId };
  } catch (err) {
    const msg = err instanceof Error ? err.message : String(err);
    const isPasswordError =
      msg.toLowerCase().includes('password') ||
      (err as { name?: string })?.name === 'PasswordException';
    return { ok: false, needsPassword: isPasswordError, error: msg };
  }
}

export async function openPdfWithFeedback(
  source: OpenedPdfSource,
  onPasswordPrompt?: (source: OpenedPdfSource) => void,
  password?: string
): Promise<boolean> {
  const res = await openPdfSourceAsTab(source, password);
  if (res.ok) return true;
  if (res.needsPassword && onPasswordPrompt) {
    onPasswordPrompt(source);
    return false;
  }
  const st = useWorkspaceStore.getState();
  const prefix =
    st.language === 'vi'
      ? `Không thể mở "${source.name}"`
      : `Unable to open "${source.name}"`;
  st.pushToast(`${prefix}: ${res.error || ''}`, 'rose');
  return false;
}

export async function openSampleDocument() {
  const bytes = await generateInteractiveSamplePdf();
  await openPdfSourceAsTab({
    name: 'HopDong_ThietKe_MinPDF_Demo.pdf',
    bytes,
    lastModified: Date.now(),
  });
}

export async function reloadTabWithNewBytes(
  tabId: string,
  newBytes: Uint8Array,
  opts?: {
    filePath?: string;
    fileHandle?: FileSystemFileHandle;
    name?: string;
    password?: string | null;
    resetEdits?: boolean;
    markClean?: boolean;
    isEncryptedOverride?: boolean;
    diskLastModified?: number;
  }
) {
  const store = useWorkspaceStore.getState();
  const tab = store.tabs.find((t) => t.id === tabId);
  if (!tab) return;
  const bridge = getPlatformBridge();
  const effectivePassword =
    opts?.password === null ? undefined : opts?.password ?? tab.password;

  const freshDoc = await loadPdfDocument(newBytes, effectivePassword);
  const [freshPages, rustAnnots] = await Promise.all([
    extractPageDescriptors(freshDoc),
    opts?.resetEdits !== false && bridge.isDesktop
      ? bridge.readAnnotationsNative(newBytes, effectivePassword).catch(() => null)
      : Promise.resolve(null),
  ]);
  const reloadedAnnotations =
    opts?.resetEdits !== false
      ? rustAnnots !== null
        ? mapNativeAnnotations(rustAnnots, freshPages)
        : await extractNativeAnnotations(freshDoc, freshPages)
      : undefined;

  const nextVersion = tab.byteVersion + 1;
  const nextKey = `${tab.id}:${nextVersion}`;
  evictTabProxy(tab.id, nextKey);
  proxyCache.set(nextKey, freshDoc);

  store.replaceDocumentBytesAfterSave(tab.id, newBytes, {
    filePath: opts?.filePath,
    fileHandle: opts?.fileHandle,
    name: opts?.name,
    password: opts?.password,
    resetEdits: opts?.resetEdits ?? true,
    newPages: freshPages,
    newAnnotations: reloadedAnnotations,
    markClean: opts?.markClean ?? true,
    isEncryptedOverride: opts?.isEncryptedOverride,
    diskLastModified: opts?.diskLastModified,
  });
}

export async function saveActiveTab(saveAs = false): Promise<boolean> {
  const store = useWorkspaceStore.getState();
  const tab = store.tabs.find((t) => t.id === store.activeTabId);
  if (!tab) return false;
  const t = translations[store.language];
  const bridge = getPlatformBridge();

  // P1-13: Detect external modification on disk before overwriting in-place
  if (!saveAs && tab.filePath && tab.diskLastModified && bridge.isDesktop) {
    const currentMtime = await bridge.statFileMtime(tab.filePath).catch(() => null);
    if (currentMtime && currentMtime > tab.diskLastModified + 1500) {
      const overwriteMsg =
        store.language === 'vi'
          ? `Tệp "${tab.name}" đã bị thay đổi bên ngoài kể từ lúc bạn mở.\n\nNhấn OK để ghi đè lên tệp hiện tại, hoặc Cancel để hủy lưu (bạn có thể dùng "Lưu thành..." để giữ bản cũ).`
          : `"${tab.name}" was modified externally on disk since you opened it.\n\nClick OK to overwrite it, or Cancel to abort (use "Save As..." to keep the external copy).`;
      const proceed = await bridge.confirmDialog(overwriteMsg, 'MinPDF');
      if (!proceed) return false;
    }
  }

  // Warn user if there are unapplied redaction marks so they don't lose them silently on normal Save (`P1-17`: native dialog)
  let applyRedactionsOnSave = false;
  if (tab.edits.redactions.length > 0) {
    const msg =
      store.language === 'vi'
        ? `Tài liệu đang có ${tab.edits.redactions.length} vùng Redaction chưa áp dụng vĩnh viễn.\n\nNhấn OK để đốt cứng & xóa vĩnh viễn các vùng Redaction này vào tệp lưu, hoặc Cancel để lưu bình thường (giữ nguyên các vùng che chờ áp dụng).`
        : `This document has ${tab.edits.redactions.length} pending redaction marks.\n\nClick OK to permanently burn & purge them into the saved file, or Cancel to save without burning redactions yet.`;
    applyRedactionsOnSave = await bridge.confirmDialog(msg, 'MinPDF');
  }

  store.setSaving(true);
  try {
    const serialized = await serializeEditedPdf(tab.bytes, tab.edits, {
      password: tab.password,
      flattenForms: store.toolStyle.flattenForms ?? store.toolStyle.flattenOnSave,
      flattenAnnotations: store.toolStyle.flattenAnnotations ?? false,
      applyRedactionsPermanently: applyRedactionsOnSave,
      rasterBurnRedactedPages: applyRedactionsOnSave && !bridge.isDesktop,
    });

    const result = saveAs
      ? await bridge.savePdfAs(tab.name, serialized)
      : await bridge.savePdfInPlace(
          { name: tab.name, filePath: tab.filePath, fileHandle: tab.fileHandle },
          serialized
        );

    if (!result.success) {
      if (result.error !== 'cancelled') {
        store.pushToast(`${t.notifications.saveFailed}: ${result.error || ''}`, 'rose');
      }
      return false;
    }

    const pendingRedactionsBackup = applyRedactionsOnSave ? [] : [...tab.edits.redactions];
    const savedPath = result.filePath || tab.filePath;
    const latestMtime =
      savedPath && bridge.isDesktop
        ? (await bridge.statFileMtime(savedPath).catch(() => null)) ?? Date.now()
        : Date.now();

    await reloadTabWithNewBytes(tab.id, serialized, {
      filePath: result.filePath,
      fileHandle: result.fileHandle,
      name: result.fileName || tab.name,
      resetEdits: true,
      markClean: true,
      diskLastModified: latestMtime,
    });

    if (pendingRedactionsBackup.length > 0) {
      // P1-17: Restore pending redaction marks mapped to fresh pageUid WITHOUT marking tab dirty!
      useWorkspaceStore
        .getState()
        .restorePendingRedactionsClean(tab.id, pendingRedactionsBackup);
    }

    await clearAutosaveDraft(tab);
    store.pushToast(t.notifications.savedSuccess, 'emerald');
    return true;
  } catch (err) {
    store.pushToast(
      `${t.notifications.saveFailed}: ${err instanceof Error ? err.message : String(err)}`,
      'rose'
    );
    return false;
  } finally {
    store.setSaving(false);
  }
}

export async function createPdfFromImageFiles(files: File[]): Promise<Uint8Array> {
  const doc = await PDFDocument.create();
  for (const file of files) {
    const buf = new Uint8Array(await file.arrayBuffer());
    const isPng = file.type.includes('png') || file.name.toLowerCase().endsWith('.png');
    const isJpg =
      file.type.includes('jpeg') ||
      file.type.includes('jpg') ||
      file.name.toLowerCase().endsWith('.jpg') ||
      file.name.toLowerCase().endsWith('.jpeg');

    let embedded;
    if (isPng) {
      embedded = await doc.embedPng(buf);
    } else if (isJpg) {
      embedded = await doc.embedJpg(buf);
    } else {
      const bitmap = await createImageBitmap(file);
      const canvas = document.createElement('canvas');
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        bitmap.close();
        throw new Error(`Unable to create 2D canvas context for "${file.name}"`);
      }
      ctx.drawImage(bitmap, 0, 0);
      bitmap.close();
      const pngBlob = await new Promise<Blob | null>((resolve) =>
        canvas.toBlob((b) => resolve(b), 'image/png')
      );
      canvas.width = 0;
      canvas.height = 0;
      if (!pngBlob) {
        throw new Error(`Failed to convert image "${file.name}" to PNG (canvas size exceeded)`);
      }
      embedded = await doc.embedPng(new Uint8Array(await pngBlob.arrayBuffer()));
    }

    const page = doc.addPage([embedded.width, embedded.height]);
    page.drawImage(embedded, { x: 0, y: 0, width: embedded.width, height: embedded.height });
  }
  return new Uint8Array(await doc.save({ useObjectStreams: true }));
}

/** Extracts PageDescriptors referencing pages from an external PDF file for insertion into PageOrganizer */
export async function buildExternalPageDescriptors(bytes: Uint8Array): Promise<PageDescriptor[]> {
  let binary = '';
  const chunkSize = 0x8000;
  for (let i = 0; i < bytes.length; i += chunkSize) {
    binary += String.fromCharCode(...bytes.subarray(i, i + chunkSize));
  }
  const base64 = btoa(binary);
  const doc = await loadPdfDocument(bytes);
  try {
    const descriptors: PageDescriptor[] = [];
    for (let i = 1; i <= doc.numPages; i++) {
      const page = await doc.getPage(i);
      const vp = page.getViewport({ scale: 1 });
      descriptors.push({
        uid: crypto.randomUUID(),
        sourcePageIndex: null,
        externalPdfBase64: base64,
        externalSourcePageIndex: i,
        rotationDelta: 0,
        widthPt: vp.width,
        heightPt: vp.height,
      });
    }
    return descriptors;
  } finally {
    await doc.destroy().catch(() => {});
  }
}

export async function exportAllPagesAsImagesZip(
  tab: OpenDocumentTab,
  format: 'png' | 'jpeg' | 'webp',
  dpi: number
): Promise<Uint8Array> {
  // Always bake unsaved edits (annotations, text edits, signatures, watermarks, crops, rotations) before exporting!
  const effectiveBytes = tab.isDirty
    ? await serializeEditedPdf(tab.bytes, tab.edits, { password: tab.password })
    : tab.bytes;

  const doc = tab.isDirty
    ? await loadPdfDocument(effectiveBytes, tab.password)
    : await getOrLoadPdfProxy(tab);

  try {
    const { default: JSZip } = await import('jszip');
    const zip = new JSZip();
    const scale = dpi / 72;
    const mime = format === 'png' ? 'image/png' : format === 'webp' ? 'image/webp' : 'image/jpeg';

    for (let i = 1; i <= doc.numPages; i++) {
      const page = await doc.getPage(i);
      const viewport = page.getViewport({ scale });
      const canvas = document.createElement('canvas');
      canvas.width = Math.max(1, Math.round(viewport.width));
      canvas.height = Math.max(1, Math.round(viewport.height));
      const ctx = canvas.getContext('2d');
      if (!ctx) {
        throw new Error(`Failed to allocate 2D canvas for page ${i} at ${dpi} DPI`);
      }
      ctx.fillStyle = '#FFFFFF';
      ctx.fillRect(0, 0, canvas.width, canvas.height);
      await page.render({ canvasContext: ctx, viewport }).promise;

      const blob = await new Promise<Blob | null>((resolve) =>
        canvas.toBlob((b) => resolve(b), mime, 0.92)
      );
      canvas.width = 0;
      canvas.height = 0;
      if (!blob) {
        throw new Error(
          `Không thể xuất trang ${i} ở ${dpi} DPI (vượt giới hạn bộ nhớ canvas). Hãy chọn DPI thấp hơn.`
        );
      }
      const bytes = new Uint8Array(await blob.arrayBuffer());
      const padded = String(i).padStart(3, '0');
      zip.file(`page_${padded}.${format === 'jpeg' ? 'jpg' : format}`, bytes);
    }

    return await zip.generateAsync({ type: 'uint8array' });
  } finally {
    if (tab.isDirty) {
      await doc.destroy().catch(() => {});
    }
  }
}

export function exportAnnotationsToMarkdown(tab: OpenDocumentTab): string {
  const lines: string[] = [
    `# Chú thích & Ghi chú — ${tab.name}`,
    `_Xuất từ MinPDF vào ${new Date().toLocaleString('vi-VN')}_`,
    '',
  ];
  const grouped = new Map<number, typeof tab.edits.annotations>();
  for (const ann of tab.edits.annotations) {
    const list = grouped.get(ann.pageNumber) || [];
    list.push(ann);
    grouped.set(ann.pageNumber, list);
  }
  const sortedPages = Array.from(grouped.keys()).sort((a, b) => a - b);
  for (const p of sortedPages) {
    lines.push(`## Trang ${p}`);
    for (const ann of grouped.get(p) || []) {
      lines.push(
        `- **[${ann.kind.toUpperCase()}]** (${ann.author}) ${ann.text || '(Đánh dấu hình học / Vẽ tay)'}`
      );
      for (const reply of ann.replies || []) {
        lines.push(`  - _${reply.author}_: ${reply.content}`);
      }
    }
    lines.push('');
  }
  return lines.join('\n');
}

export function exportAnnotationsToJson(tab: OpenDocumentTab): string {
  return JSON.stringify(
    {
      format: 'MinPDF-Annotations-v1',
      document: tab.name,
      exportedAt: new Date().toISOString(),
      annotations: tab.edits.annotations,
    },
    null,
    2
  );
}

export function exportFormDataToJson(tab: OpenDocumentTab): string {
  const custom: Record<string, string | boolean> = {};
  for (const f of tab.edits.formFields) {
    custom[f.name] = f.value;
  }
  return JSON.stringify(
    {
      format: 'MinPDF-FormData-v1',
      document: tab.name,
      exportedAt: new Date().toISOString(),
      nativeFormValues: tab.edits.nativeFormValues,
      customFormValues: custom,
    },
    null,
    2
  );
}

export async function printActiveDocument(tab: OpenDocumentTab) {
  const store = useWorkspaceStore.getState();
  try {
    // P1-03: Strip encryption on temporary print copy so password-protected PDFs print reliably
    const bytes = await serializeEditedPdf(tab.bytes, tab.edits, {
      password: tab.password,
      preserveEncryption: false,
      flattenForms: true,
      flattenAnnotations: true,
    });
    const safeCopy = new Uint8Array(bytes.byteLength);
    safeCopy.set(bytes);
    const blob = new Blob([safeCopy.buffer], { type: 'application/pdf' });
    const url = URL.createObjectURL(blob);
    const iframe = document.createElement('iframe');
    iframe.style.position = 'fixed';
    iframe.style.right = '0';
    iframe.style.bottom = '0';
    iframe.style.width = '1px';
    iframe.style.height = '1px';
    iframe.style.opacity = '0';
    iframe.style.pointerEvents = 'none';
    iframe.style.border = '0';

    let cleaned = false;
    const cleanup = () => {
      if (cleaned) return;
      cleaned = true;
      iframe.remove();
      URL.revokeObjectURL(url);
    };

    // Guaranteed cleanup even if onload never fires in WebView2
    const safetyTimer = window.setTimeout(cleanup, 65000);

    iframe.onload = () => {
      window.setTimeout(() => {
        try {
          iframe.contentWindow?.focus();
          iframe.contentWindow?.print();
        } catch {
          window.print();
        } finally {
          window.setTimeout(() => {
            window.clearTimeout(safetyTimer);
            cleanup();
          }, 45000);
        }
      }, 300);
    };
    iframe.onerror = () => {
      window.clearTimeout(safetyTimer);
      cleanup();
      store.pushToast(
        store.language === 'vi'
          ? 'Không thể khởi tạo hộp thoại in PDF trong trình duyệt.'
          : 'Unable to open PDF print dialog.',
        'rose'
      );
    };

    iframe.src = url;
    document.body.appendChild(iframe);
  } catch (err) {
    store.pushToast(
      `${store.language === 'vi' ? 'Lỗi chuẩn bị in tài liệu' : 'Print preparation failed'}: ${
        err instanceof Error ? err.message : String(err)
      }`,
      'rose'
    );
  }
}
