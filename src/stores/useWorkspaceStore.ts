import { create } from 'zustand';
import { immer } from 'zustand/middleware/immer';
import { current, isDraft } from 'immer';
import type {
  ActiveTool,
  AddedAttachmentItem,
  CustomBookmark,
  CustomFormField,
  DocumentEditsSnapshot,
  FontFamilyChoice,
  HeaderFooterConfig,
  InsertedImageItem,
  Language,
  LeftDockTab,
  MeasureUnit,
  OcrPageResult,
  OpenDocumentTab,
  PageCropConfig,
  PageDescriptor,
  PaperTheme,
  PdfAnnotation,
  PdfMetadataInfo,
  PlacedSignature,
  RecentFileEntry,
  RedactionMark,
  RightDockTab,
  SavedSignature,
  SearchMatch,
  TextEditItem,
  ViewLayoutMode,
  WatermarkConfig,
  WorkspaceMode,
} from '@/types/pdf';

export interface ToolStyleSettings {
  strokeColor: string;
  fillColor: string;
  strokeWidth: number;
  opacity: number;
  dashed: boolean;
  fontFamily: FontFamilyChoice;
  fontSize: number;
  bold: boolean;
  italic: boolean;
  underline: boolean;
  strikethrough: boolean;
  textColor: string;
  textBackgroundColor: string;
  textBorderColor: string;
  textBorderWidth: number;
  textPadding: number;
  textRotation: number;
  lineHeight: number;
  letterSpacing: number;
  textTransform: 'none' | 'uppercase' | 'lowercase' | 'capitalize';
  align: 'left' | 'center' | 'right';
  stampPreset: string;
  customStampText: string;
  stampImageDataUrl?: string;
  measureUnit: MeasureUnit;
  /** Drawing scale multiplier (1 = 1:1 true PDF scale; e.g. 100 for 1:100 architectural blueprint) */
  measureScaleFactor: number;
  redactionOverlayText: string;
  redactionFillColor: string;
  flattenOnSave: boolean;
  flattenForms: boolean;
  flattenAnnotations: boolean;
}

export interface ToastItem {
  id: string;
  message: string;
  tone: 'cyan' | 'emerald' | 'amber' | 'rose';
}

export type ActiveModalType =
  | null
  | 'organizer'
  | 'layout'
  | 'mergeSplit'
  | 'signature'
  | 'security'
  | 'ocr'
  | 'convert'
  | 'shortcuts'
  | 'settings';

const STORAGE_SIGNATURES_KEY = 'minpdf_signature_vault_v1';
const STORAGE_RECENT_KEY = 'minpdf_recent_files_v1';
const STORAGE_LANG_KEY = 'minpdf_language_v1';
const STORAGE_AUTHOR_KEY = 'minpdf_author_name_v1';
const STORAGE_PREFS_KEY = 'minpdf_preferences_v1';

interface StoredPreferences {
  paperTheme: PaperTheme;
  viewLayout: ViewLayoutMode;
  defaultZoom: number;
  leftDockOpen: boolean;
  autosaveEnabled: boolean;
  restoreSessionEnabled: boolean;
}

const DEFAULT_PREFERENCES: StoredPreferences = {
  paperTheme: 'original',
  viewLayout: 'continuous',
  defaultZoom: 1.15,
  leftDockOpen: true,
  autosaveEnabled: true,
  restoreSessionEnabled: true,
};

function normalizePathKey(p: string): string {
  return p.replace(/^\\\\\?\\/, '').replace(/\\/g, '/').toLowerCase();
}

const tabCloseListeners = new Set<(tabId: string) => void>();

export function registerTabCloseListener(fn: (tabId: string) => void): () => void {
  tabCloseListeners.add(fn);
  return () => tabCloseListeners.delete(fn);
}

function loadStoredJson<T>(key: string, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    return JSON.parse(raw) as T;
  } catch {
    return fallback;
  }
}

function saveStoredJson(key: string, value: unknown): boolean {
  try {
    localStorage.setItem(key, JSON.stringify(value));
    return true;
  } catch {
    return false;
  }
}

export function createEmptyEdits(
  pages: PageDescriptor[],
  metadata?: Partial<PdfMetadataInfo>,
  bookmarks?: CustomBookmark[]
): DocumentEditsSnapshot {
  const visible = pages.filter((p) => !p.deleted);
  const stampBookmarks = (nodes: CustomBookmark[]): CustomBookmark[] =>
    nodes.map((n) => ({
      ...n,
      pageUid: n.pageUid || visible[n.pageNumber - 1]?.uid,
      children: stampBookmarks(n.children || []),
    }));

  return {
    pages,
    annotations: [],
    textEdits: [],
    images: [],
    formFields: [],
    nativeFormValues: {},
    signatures: [],
    redactions: [],
    bookmarks: stampBookmarks(bookmarks || []),
    crops: {},
    watermark: {
      enabled: false,
      mode: 'text',
      text: 'MINPDF CONFIDENTIAL',
      imageDataUrl: undefined,
      imageScale: 0.42,
      color: '#D4933E',
      opacity: 0.18,
      fontSize: 48,
      rotation: -35,
      tiled: false,
      layer: 'over',
      pageRange: '',
    },
    headerFooter: {
      enabled: false,
      headerLeft: '',
      headerCenter: '',
      headerRight: '{date}',
      footerLeft: '',
      footerCenter: 'Trang {page} / {total}',
      footerRight: '',
      fontSize: 10,
      color: '#334155',
      marginPt: 28,
      batesPrefix: 'DOC-',
      batesStart: 1,
      batesDigits: 4,
    },
    ocrLayers: {},
    addedAttachments: [],
    removedAttachmentNames: [],
    deletedNativeAnnotIds: [],
    metadata: {
      title: metadata?.title ?? '',
      author: metadata?.author ?? '',
      subject: metadata?.subject ?? '',
      keywords: metadata?.keywords ?? '',
      creator: metadata?.creator ?? '',
      producer: metadata?.producer ?? '',
      creationDate: metadata?.creationDate,
      modificationDate: metadata?.modificationDate,
      isEncrypted: metadata?.isEncrypted,
      fileSizeBytes: metadata?.fileSizeBytes,
    },
  };
}

function cloneEdits(edits: DocumentEditsSnapshot): DocumentEditsSnapshot {
  // P1-15: Unwrap Immer Draft proxy via `current()` so structuredClone succeeds without DataCloneError!
  const plain = isDraft(edits) ? current(edits) : edits;
  if (typeof structuredClone === 'function') {
    try {
      return structuredClone(plain);
    } catch {
      // Fall back to JSON clone only if a non-cloneable field somehow exists
    }
  }
  return JSON.parse(JSON.stringify(plain)) as DocumentEditsSnapshot;
}

/**
 * Keeps every page-bound edit anchored to its immutable PageDescriptor.uid
 * whenever pages are reordered, deleted, inserted, or duplicated.
 */
export function syncEditsWithPageLayout(
  edits: DocumentEditsSnapshot,
  oldVisibleUids: string[]
) {
  const newVisiblePages = edits.pages.filter((p) => !p.deleted);
  const uidToNewPageNum = new Map<string, number>();
  newVisiblePages.forEach((p, idx) => {
    uidToNewPageNum.set(p.uid, idx + 1);
  });

  // Check if visible layout actually changed
  const layoutChanged =
    oldVisibleUids.length !== newVisiblePages.length ||
    oldVisibleUids.some((uid, idx) => newVisiblePages[idx]?.uid !== uid);

  const resolvePageUid = (item: { pageNumber: number; pageUid?: string }): string | undefined => {
    if (item.pageUid) return item.pageUid;
    return oldVisibleUids[item.pageNumber - 1] || newVisiblePages[item.pageNumber - 1]?.uid;
  };

  if (!layoutChanged) {
    // Still stamp missing pageUids for newly added items
    for (const a of edits.annotations) {
      if (!a.pageUid) a.pageUid = newVisiblePages[a.pageNumber - 1]?.uid;
    }
    for (const t of edits.textEdits) {
      if (!t.pageUid) t.pageUid = newVisiblePages[t.pageNumber - 1]?.uid;
    }
    for (const im of edits.images) {
      if (!im.pageUid) im.pageUid = newVisiblePages[im.pageNumber - 1]?.uid;
    }
    for (const f of edits.formFields) {
      if (!f.pageUid) f.pageUid = newVisiblePages[f.pageNumber - 1]?.uid;
    }
    for (const s of edits.signatures) {
      if (!s.pageUid) s.pageUid = newVisiblePages[s.pageNumber - 1]?.uid;
    }
    for (const r of edits.redactions) {
      if (!r.pageUid) r.pageUid = newVisiblePages[r.pageNumber - 1]?.uid;
    }
    return;
  }

  const remapList = <T extends { pageNumber: number; pageUid?: string }>(items: T[]): T[] => {
    const out: T[] = [];
    for (const item of items) {
      const uid = resolvePageUid(item);
      if (uid && uidToNewPageNum.has(uid)) {
        item.pageUid = uid;
        item.pageNumber = uidToNewPageNum.get(uid)!;
        out.push(item);
      }
      // If the page was deleted, drop items that belonged exclusively to it
    }
    return out;
  };

  edits.annotations = remapList(edits.annotations);
  edits.textEdits = remapList(edits.textEdits);
  edits.images = remapList(edits.images);
  edits.formFields = remapList(edits.formFields);
  edits.signatures = remapList(edits.signatures);
  edits.redactions = remapList(edits.redactions);

  // Remap crops map
  const nextCrops: Record<number, PageCropConfig> = {};
  for (const [oldNumStr, crop] of Object.entries(edits.crops)) {
    const oldNum = Number(oldNumStr);
    const uid = crop.pageUid || oldVisibleUids[oldNum - 1];
    if (uid && uidToNewPageNum.has(uid)) {
      const newNum = uidToNewPageNum.get(uid)!;
      nextCrops[newNum] = { ...crop, pageUid: uid, pageNumber: newNum };
    }
  }
  edits.crops = nextCrops;

  // Remap OCR layers map
  const nextOcr: Record<number, OcrPageResult> = {};
  for (const [oldNumStr, ocr] of Object.entries(edits.ocrLayers)) {
    const oldNum = Number(oldNumStr);
    const uid = ocr.pageUid || oldVisibleUids[oldNum - 1];
    if (uid && uidToNewPageNum.has(uid)) {
      const newNum = uidToNewPageNum.get(uid)!;
      nextOcr[newNum] = { ...ocr, pageUid: uid, pageNumber: newNum };
    }
  }
  edits.ocrLayers = nextOcr;

  // Remap Bookmarks recursively (keep bookmark clamped if target page deleted)
  const maxPage = Math.max(1, newVisiblePages.length);
  const remapBookmarks = (nodes: CustomBookmark[]): CustomBookmark[] =>
    nodes.map((node) => {
      const uid = node.pageUid || oldVisibleUids[node.pageNumber - 1];
      const mapped = uid ? uidToNewPageNum.get(uid) : undefined;
      return {
        ...node,
        pageUid: mapped ? uid : newVisiblePages[Math.min(maxPage, Math.max(1, node.pageNumber)) - 1]?.uid,
        pageNumber: mapped ?? Math.min(maxPage, Math.max(1, node.pageNumber)),
        children: remapBookmarks(node.children || []),
      };
    });
  edits.bookmarks = remapBookmarks(edits.bookmarks);
}

export interface WorkspaceState {
  language: Language;
  authorName: string;
  mode: WorkspaceMode;
  activeTool: ActiveTool;
  toolStyle: ToolStyleSettings;
  paperTheme: PaperTheme;
  viewLayout: ViewLayoutMode;
  presentationMode: boolean;

  leftDockOpen: boolean;
  leftDockTab: LeftDockTab;
  rightDockOpen: boolean;
  rightDockTab: RightDockTab;
  commandPaletteOpen: boolean;
  activeModal: ActiveModalType;

  tabs: OpenDocumentTab[];
  activeTabId: string | null;
  splitView: boolean;
  splitTabId: string | null;
  syncScroll: boolean;

  selectedAnnotationId: string | null;
  selectedTextEditId: string | null;
  selectedImageId: string | null;
  selectedSignatureId: string | null;
  selectedFormFieldId: string | null;
  activeSignatureToPlace: SavedSignature | null;

  searchQuery: string;
  searchCaseSensitive: boolean;
  searchWholeWord: boolean;
  searchRegex: boolean;
  searchRegexError: string | null;
  searchMatches: SearchMatch[];
  activeSearchMatchIndex: number;

  savedSignatures: SavedSignature[];
  recentFiles: RecentFileEntry[];
  toasts: ToastItem[];
  isSaving: boolean;

  // Actions
  setLanguage: (lang: Language) => void;
  setAuthorName: (name: string) => void;
  setMode: (mode: WorkspaceMode) => void;
  setActiveTool: (tool: ActiveTool) => void;
  updateToolStyle: (patch: Partial<ToolStyleSettings>) => void;
  setPaperTheme: (theme: PaperTheme) => void;
  setViewLayout: (layout: ViewLayoutMode) => void;
  setPresentationMode: (val: boolean) => void;

  setLeftDock: (open: boolean, tab?: LeftDockTab) => void;
  setRightDock: (open: boolean, tab?: RightDockTab) => void;
  setCommandPaletteOpen: (open: boolean) => void;
  setActiveModal: (modal: ActiveModalType) => void;

  openDocumentTab: (tab: OpenDocumentTab) => void;
  closeTab: (tabId: string) => void;
  setActiveTab: (tabId: string) => void;
  reorderTabs: (fromIndex: number, toIndex: number) => void;
  toggleSplitView: () => void;
  setSplitTabId: (tabId: string | null) => void;
  setSyncScroll: (val: boolean) => void;

  setCurrentPage: (tabId: string, page: number) => void;
  setZoom: (tabId: string, zoom: number) => void;
  rotateView: (tabId: string, deltaDeg: number) => void;
  setSaving: (saving: boolean) => void;

  /** Captures a single undo checkpoint (call on drag-start / input-focus) */
  pushUndoCheckpoint: (tabId?: string) => void;
  /** Generic edit helper; pass recordHistory:false during continuous drags/typing after pushUndoCheckpoint */
  mutateActiveEdits: (
    mutator: (edits: DocumentEditsSnapshot) => void,
    opts?: { recordHistory?: boolean }
  ) => void;
  undo: (tabId?: string) => void;
  redo: (tabId?: string) => void;

  // Selection helpers (mutually exclusive)
  clearSelection: () => void;
  selectAnnotation: (id: string | null) => void;
  selectTextEdit: (id: string | null) => void;
  selectImageItem: (id: string | null) => void;
  selectSignature: (id: string | null) => void;
  selectFormField: (id: string | null) => void;

  // Granular edit helpers
  addAnnotation: (ann: PdfAnnotation) => void;
  updateAnnotation: (id: string, patch: Partial<PdfAnnotation>, recordHistory?: boolean) => void;
  deleteAnnotation: (id: string) => void;

  addTextEdit: (item: TextEditItem) => void;
  updateTextEdit: (id: string, patch: Partial<TextEditItem>, recordHistory?: boolean) => void;
  deleteTextEdit: (id: string) => void;

  addImageItem: (item: InsertedImageItem) => void;
  updateImageItem: (id: string, patch: Partial<InsertedImageItem>, recordHistory?: boolean) => void;
  deleteImageItem: (id: string) => void;

  addFormField: (field: CustomFormField) => void;
  updateFormField: (id: string, patch: Partial<CustomFormField>, recordHistory?: boolean) => void;
  deleteFormField: (id: string) => void;
  setNativeFormValue: (fieldName: string, value: string | boolean, recordHistory?: boolean) => void;
  resetFormValues: () => void;

  saveSignatureToVault: (sig: SavedSignature) => void;
  deleteSignatureFromVault: (id: string) => void;
  setActiveSignatureToPlace: (sig: SavedSignature | null) => void;
  addPlacedSignature: (sig: PlacedSignature) => void;
  updatePlacedSignature: (
    id: string,
    patch: Partial<PlacedSignature>,
    recordHistory?: boolean
  ) => void;
  deletePlacedSignature: (id: string) => void;

  addRedactionMark: (mark: RedactionMark) => void;
  addRedactionMarksBatch: (marks: RedactionMark[]) => void;
  restorePendingRedactionsClean: (tabId: string, marks: RedactionMark[]) => void;
  deleteRedactionMark: (id: string) => void;
  clearAppliedRedactions: () => void;

  addBookmark: (title: string, pageNumber: number, parentId?: string) => void;
  renameBookmark: (id: string, title: string) => void;
  deleteBookmark: (id: string) => void;

  addAttachmentItem: (att: AddedAttachmentItem) => void;
  removeAttachmentItem: (nameOrId: string, isAdded: boolean) => void;

  setPageCrop: (pageNumber: number, crop: PageCropConfig | null) => void;
  applyCropToPages: (crop: Omit<PageCropConfig, 'pageNumber' | 'pageUid'>, scope: 'all' | 'odd' | 'even') => void;
  setWatermark: (config: Partial<WatermarkConfig>, recordHistory?: boolean) => void;
  setHeaderFooter: (config: Partial<HeaderFooterConfig>, recordHistory?: boolean) => void;
  setMetadata: (meta: Partial<PdfMetadataInfo>, recordHistory?: boolean) => void;
  setOcrPageResult: (pageNumber: number, result: OcrPageResult) => void;

  defaultZoom: number;
  autosaveEnabled: boolean;
  restoreSessionEnabled: boolean;
  setDefaultZoom: (zoom: number) => void;
  setAutosaveEnabled: (enabled: boolean) => void;
  setRestoreSessionEnabled: (enabled: boolean) => void;
  removeRecentFile: (id: string) => void;
  clearRecentFiles: () => void;
  restoreTabEditsFromDraft: (tabId: string, draftEdits: DocumentEditsSnapshot) => void;

  replaceDocumentBytesAfterSave: (
    tabId: string,
    newBytes: Uint8Array,
    opts?: {
      filePath?: string;
      fileHandle?: FileSystemFileHandle;
      name?: string;
      password?: string | null;
      resetEdits?: boolean;
      newPages?: PageDescriptor[];
      newAnnotations?: PdfAnnotation[];
      markClean?: boolean;
      isEncryptedOverride?: boolean;
      diskLastModified?: number;
    }
  ) => void;

  setSearchOptions: (patch: {
    query?: string;
    caseSensitive?: boolean;
    wholeWord?: boolean;
    regex?: boolean;
  }) => void;
  setSearchRegexError: (err: string | null) => void;
  setSearchMatches: (matches: SearchMatch[]) => void;
  setActiveSearchMatchIndex: (idx: number) => void;

  pushToast: (message: string, tone?: ToastItem['tone']) => void;
  dismissToast: (id: string) => void;
}

const DEFAULT_TOOL_FOR_MODE: Record<WorkspaceMode, ActiveTool> = {
  view: 'select',
  annotate: 'highlight',
  edit: 'editText',
  organize: 'crop',
  forms: 'select', // allows clicking native AcroForms immediately in Forms mode
  security: 'redactArea',
};

const initialPrefs: StoredPreferences = {
  ...DEFAULT_PREFERENCES,
  ...loadStoredJson<Partial<StoredPreferences>>(STORAGE_PREFS_KEY, {}),
};

export const useWorkspaceStore = create<WorkspaceState>()(
  immer((set, get) => ({
    language: loadStoredJson<Language>(STORAGE_LANG_KEY, 'vi'),
    authorName: loadStoredJson<string>(STORAGE_AUTHOR_KEY, 'MinPDF User'),
    mode: 'view',
    activeTool: 'select',
    toolStyle: {
      strokeColor: '#D4933E',
      fillColor: 'rgba(212, 147, 62, 0.22)',
      strokeWidth: 2.5,
      opacity: 0.9,
      dashed: false,
      fontFamily: 'sans',
      fontSize: 13,
      bold: false,
      italic: false,
      underline: false,
      strikethrough: false,
      textColor: '#0F172A',
      textBackgroundColor: 'transparent',
      textBorderColor: '#D4933E',
      textBorderWidth: 0,
      textPadding: 2,
      textRotation: 0,
      lineHeight: 1.28,
      letterSpacing: 0,
      textTransform: 'none',
      align: 'left',
      stampPreset: 'APPROVED',
      customStampText: 'ĐÃ DUYỆT',
      stampImageDataUrl: undefined,
      measureUnit: 'mm',
      measureScaleFactor: 1, // 1:1 physical PDF points -> unit via pointsToUnit
      redactionOverlayText: '[MẬT]',
      redactionFillColor: '#141210',
      flattenOnSave: false,
      flattenForms: false,
      flattenAnnotations: false,
    },
    paperTheme: initialPrefs.paperTheme,
    viewLayout: initialPrefs.viewLayout,
    defaultZoom: initialPrefs.defaultZoom,
    autosaveEnabled: initialPrefs.autosaveEnabled,
    restoreSessionEnabled: initialPrefs.restoreSessionEnabled,
    presentationMode: false,

    leftDockOpen: initialPrefs.leftDockOpen,
    leftDockTab: 'thumbnails',
    rightDockOpen: false,
    rightDockTab: 'search',
    commandPaletteOpen: false,
    activeModal: null,

    tabs: [],
    activeTabId: null,
    splitView: false,
    splitTabId: null,
    syncScroll: true,

    selectedAnnotationId: null,
    selectedTextEditId: null,
    selectedImageId: null,
    selectedSignatureId: null,
    selectedFormFieldId: null,
    activeSignatureToPlace: null,

    searchQuery: '',
    searchCaseSensitive: false,
    searchWholeWord: false,
    searchRegex: false,
    searchRegexError: null,
    searchMatches: [],
    activeSearchMatchIndex: 0,

    savedSignatures: loadStoredJson<SavedSignature[]>(STORAGE_SIGNATURES_KEY, []),
    recentFiles: loadStoredJson<RecentFileEntry[]>(STORAGE_RECENT_KEY, []),
    toasts: [],
    isSaving: false,

    setLanguage: (lang) => {
      saveStoredJson(STORAGE_LANG_KEY, lang);
      set((state) => {
        state.language = lang;
      });
    },

    setAuthorName: (name) => {
      const clean = name.trim() || 'MinPDF User';
      saveStoredJson(STORAGE_AUTHOR_KEY, clean);
      set((state) => {
        state.authorName = clean;
      });
    },

    setMode: (mode) => {
      set((state) => {
        state.mode = mode;
        state.activeTool = DEFAULT_TOOL_FOR_MODE[mode];
        if (mode === 'annotate' || mode === 'edit' || mode === 'forms' || mode === 'security') {
          state.rightDockOpen = true;
          state.rightDockTab = mode === 'security' ? 'security' : 'properties';
        }
      });
    },

    setActiveTool: (tool) => {
      set((state) => {
        state.activeTool = tool;
      });
    },

    updateToolStyle: (patch) => {
      set((state) => {
        Object.assign(state.toolStyle, patch);
        if (patch.flattenForms !== undefined) {
          state.toolStyle.flattenOnSave = patch.flattenForms;
        } else if (patch.flattenOnSave !== undefined) {
          state.toolStyle.flattenForms = patch.flattenOnSave;
        }
      });
    },

    setPaperTheme: (theme) => {
      set((state) => {
        state.paperTheme = theme;
      });
      const st = get();
      saveStoredJson(STORAGE_PREFS_KEY, {
        paperTheme: theme,
        viewLayout: st.viewLayout,
        defaultZoom: st.defaultZoom,
        leftDockOpen: st.leftDockOpen,
        autosaveEnabled: st.autosaveEnabled,
        restoreSessionEnabled: st.restoreSessionEnabled,
      });
    },

    setViewLayout: (layout) => {
      set((state) => {
        state.viewLayout = layout;
      });
      const st = get();
      saveStoredJson(STORAGE_PREFS_KEY, {
        paperTheme: st.paperTheme,
        viewLayout: layout,
        defaultZoom: st.defaultZoom,
        leftDockOpen: st.leftDockOpen,
        autosaveEnabled: st.autosaveEnabled,
        restoreSessionEnabled: st.restoreSessionEnabled,
      });
    },

    setDefaultZoom: (zoom) => {
      const clamped = Math.max(0.5, Math.min(3.0, Number(zoom.toFixed(2))));
      set((state) => {
        state.defaultZoom = clamped;
      });
      const st = get();
      saveStoredJson(STORAGE_PREFS_KEY, {
        paperTheme: st.paperTheme,
        viewLayout: st.viewLayout,
        defaultZoom: clamped,
        leftDockOpen: st.leftDockOpen,
        autosaveEnabled: st.autosaveEnabled,
        restoreSessionEnabled: st.restoreSessionEnabled,
      });
    },

    setAutosaveEnabled: (enabled) => {
      set((state) => {
        state.autosaveEnabled = enabled;
      });
      const st = get();
      saveStoredJson(STORAGE_PREFS_KEY, {
        paperTheme: st.paperTheme,
        viewLayout: st.viewLayout,
        defaultZoom: st.defaultZoom,
        leftDockOpen: st.leftDockOpen,
        autosaveEnabled: enabled,
        restoreSessionEnabled: st.restoreSessionEnabled,
      });
    },

    setRestoreSessionEnabled: (enabled) => {
      set((state) => {
        state.restoreSessionEnabled = enabled;
      });
      const st = get();
      saveStoredJson(STORAGE_PREFS_KEY, {
        paperTheme: st.paperTheme,
        viewLayout: st.viewLayout,
        defaultZoom: st.defaultZoom,
        leftDockOpen: st.leftDockOpen,
        autosaveEnabled: st.autosaveEnabled,
        restoreSessionEnabled: enabled,
      });
    },

    removeRecentFile: (id) => {
      set((state) => {
        state.recentFiles = state.recentFiles.filter((r) => r.id !== id);
        saveStoredJson(STORAGE_RECENT_KEY, state.recentFiles);
      });
    },

    clearRecentFiles: () => {
      set((state) => {
        state.recentFiles = [];
        saveStoredJson(STORAGE_RECENT_KEY, []);
      });
    },

    restoreTabEditsFromDraft: (tabId, draftEdits) => {
      set((state) => {
        const tab = state.tabs.find((t) => t.id === tabId);
        if (!tab) return;
        tab.edits = cloneEdits(draftEdits);
        tab.pageCount = tab.edits.pages.filter((p) => !p.deleted).length || tab.pageCount;
        tab.currentPage = Math.max(1, Math.min(tab.pageCount || 1, tab.currentPage));
        tab.currentRevision = (tab.currentRevision ?? 0) + 1;
        tab.isDirty = true;
      });
    },

    setPresentationMode: (val) => {
      set((state) => {
        state.presentationMode = val;
      });
    },

    setLeftDock: (open, tab) => {
      set((state) => {
        state.leftDockOpen = open;
        if (tab) state.leftDockTab = tab;
      });
      const st = get();
      saveStoredJson(STORAGE_PREFS_KEY, {
        paperTheme: st.paperTheme,
        viewLayout: st.viewLayout,
        defaultZoom: st.defaultZoom,
        leftDockOpen: open,
        autosaveEnabled: st.autosaveEnabled,
        restoreSessionEnabled: st.restoreSessionEnabled,
      });
    },

    setRightDock: (open, tab) => {
      set((state) => {
        state.rightDockOpen = open;
        if (tab) state.rightDockTab = tab;
      });
    },

    setCommandPaletteOpen: (open) => {
      set((state) => {
        state.commandPaletteOpen = open;
      });
    },

    setActiveModal: (modal) => {
      set((state) => {
        state.activeModal = modal;
      });
    },

    openDocumentTab: (tab) => {
      set((state) => {
        if (tab.filePath) {
          const targetKey = normalizePathKey(tab.filePath);
          const existing = state.tabs.find(
            (t) => t.filePath && normalizePathKey(t.filePath) === targetKey
          );
          if (existing) {
            state.activeTabId = existing.id;
            return;
          }
        }
        const normalizedTab: OpenDocumentTab = {
          ...tab,
          zoom: tab.zoom || state.defaultZoom || 1.15,
          viewRotation: tab.viewRotation ?? 0,
          savedRevision: tab.savedRevision ?? 0,
          currentRevision: tab.currentRevision ?? 0,
          undoStack: tab.undoStack || [],
          redoStack: tab.redoStack || [],
        };
        state.tabs.push(normalizedTab);
        state.activeTabId = normalizedTab.id;
        state.searchMatches = [];
        state.searchRegexError = null;
        state.activeSearchMatchIndex = 0;

        const nextRecent: RecentFileEntry[] = [
          {
            id: normalizedTab.id,
            name: normalizedTab.name,
            filePath: normalizedTab.filePath,
            pageCount: normalizedTab.pageCount,
            sizeBytes: normalizedTab.bytes.byteLength,
            openedAt: Date.now(),
          },
          ...state.recentFiles.filter((r) => {
            if (normalizedTab.filePath && r.filePath) {
              return normalizePathKey(r.filePath) !== normalizePathKey(normalizedTab.filePath);
            }
            if (!normalizedTab.filePath && !r.filePath) {
              return !(r.name === normalizedTab.name && r.sizeBytes === normalizedTab.bytes.byteLength);
            }
            return true;
          }),
        ].slice(0, 12);
        state.recentFiles = nextRecent;
        saveStoredJson(STORAGE_RECENT_KEY, nextRecent);
      });
    },

    closeTab: (tabId) => {
      for (const listener of tabCloseListeners) {
        try {
          listener(tabId);
        } catch {
          // ignore
        }
      }
      set((state) => {
        const idx = state.tabs.findIndex((t) => t.id === tabId);
        if (idx === -1) return;
        state.tabs.splice(idx, 1);
        if (state.splitTabId === tabId) {
          state.splitTabId = null;
          state.splitView = false;
        }
        if (state.activeTabId === tabId) {
          const next = state.tabs[Math.max(0, idx - 1)] || state.tabs[0] || null;
          state.activeTabId = next ? next.id : null;
          state.selectedAnnotationId = null;
          state.selectedTextEditId = null;
          state.selectedImageId = null;
          state.selectedSignatureId = null;
          state.selectedFormFieldId = null;
        }
      });
    },

    setActiveTab: (tabId) => {
      set((state) => {
        state.activeTabId = tabId;
        state.selectedAnnotationId = null;
        state.selectedTextEditId = null;
        state.selectedImageId = null;
        state.selectedSignatureId = null;
        state.selectedFormFieldId = null;
        state.searchMatches = [];
        state.searchRegexError = null;
        state.activeSearchMatchIndex = 0;
      });
    },

    reorderTabs: (fromIndex, toIndex) => {
      set((state) => {
        if (
          fromIndex < 0 ||
          toIndex < 0 ||
          fromIndex >= state.tabs.length ||
          toIndex >= state.tabs.length ||
          fromIndex === toIndex
        ) {
          return;
        }
        const [moved] = state.tabs.splice(fromIndex, 1);
        state.tabs.splice(toIndex, 0, moved);
      });
    },

    toggleSplitView: () => {
      set((state) => {
        if (state.splitView) {
          state.splitView = false;
          state.splitTabId = null;
        } else {
          state.splitView = true;
          state.leftDockOpen = false;
          state.rightDockOpen = false;
          const active = state.tabs.find((t) => t.id === state.activeTabId);
          if (active && active.zoom > 0.9) {
            active.zoom = 0.85;
          }
          const other = state.tabs.find((t) => t.id !== state.activeTabId);
          state.splitTabId = other ? other.id : state.activeTabId;
        }
      });
    },

    setSplitTabId: (tabId) => {
      set((state) => {
        state.splitTabId = tabId;
      });
    },

    setSyncScroll: (val) => {
      set((state) => {
        state.syncScroll = val;
      });
    },

    setCurrentPage: (tabId, page) => {
      set((state) => {
        const tab = state.tabs.find((t) => t.id === tabId);
        if (!tab) return;
        const activePages = tab.edits.pages.filter((p) => !p.deleted).length || tab.pageCount;
        tab.currentPage = Math.max(1, Math.min(activePages, page));
      });
    },

    setZoom: (tabId, zoom) => {
      set((state) => {
        const tab = state.tabs.find((t) => t.id === tabId);
        if (!tab) return;
        tab.zoom = Math.max(0.25, Math.min(6.0, Math.round(zoom * 100) / 100));
      });
    },

    rotateView: (tabId, deltaDeg) => {
      set((state) => {
        const tab = state.tabs.find((t) => t.id === tabId);
        if (!tab) return;
        tab.viewRotation = (((tab.viewRotation ?? 0) + deltaDeg) % 360 + 360) % 360;
      });
    },

    setSaving: (saving) => {
      set((state) => {
        state.isSaving = saving;
      });
    },

    pushUndoCheckpoint: (tabId) => {
      set((state) => {
        const id = tabId || state.activeTabId;
        const tab = state.tabs.find((t) => t.id === id);
        if (!tab) return;
        const rev = tab.currentRevision ?? 0;
        tab.undoStack.push({ snapshot: cloneEdits(tab.edits), revision: rev });
        if (tab.undoStack.length > 60) {
          tab.undoStack.shift();
        }
        tab.redoStack = [];
      });
    },

    mutateActiveEdits: (mutator, opts) => {
      const recordHistory = opts?.recordHistory !== false;
      set((state) => {
        const tab = state.tabs.find((t) => t.id === state.activeTabId);
        if (!tab) return;
        const oldVisibleUids = tab.edits.pages.filter((p) => !p.deleted).map((p) => p.uid);
        const currRev = tab.currentRevision ?? 0;
        if (recordHistory) {
          tab.undoStack.push({ snapshot: cloneEdits(tab.edits), revision: currRev });
          if (tab.undoStack.length > 60) {
            tab.undoStack.shift();
          }
          tab.redoStack = [];
        }
        mutator(tab.edits);
        syncEditsWithPageLayout(tab.edits, oldVisibleUids);
        tab.pageCount = tab.edits.pages.filter((p) => !p.deleted).length;
        tab.currentPage = Math.max(1, Math.min(tab.pageCount || 1, tab.currentPage));
        const nextRev = currRev + 1;
        tab.currentRevision = nextRev;
        tab.isDirty = nextRev !== (tab.savedRevision ?? 0);
      });
    },

    undo: (tabId) => {
      set((state) => {
        const id = tabId || state.activeTabId;
        const tab = state.tabs.find((t) => t.id === id);
        if (!tab || tab.undoStack.length === 0) return;
        const currRev = tab.currentRevision ?? 0;
        tab.redoStack.push({ snapshot: cloneEdits(tab.edits), revision: currRev });
        const previous = tab.undoStack.pop()!;
        tab.edits = previous.snapshot;
        tab.currentRevision = previous.revision;
        tab.pageCount = tab.edits.pages.filter((p) => !p.deleted).length;
        tab.currentPage = Math.max(1, Math.min(tab.pageCount || 1, tab.currentPage));
        tab.isDirty = previous.revision !== (tab.savedRevision ?? 0);
      });
    },

    redo: (tabId) => {
      set((state) => {
        const id = tabId || state.activeTabId;
        const tab = state.tabs.find((t) => t.id === id);
        if (!tab || tab.redoStack.length === 0) return;
        const currRev = tab.currentRevision ?? 0;
        tab.undoStack.push({ snapshot: cloneEdits(tab.edits), revision: currRev });
        const next = tab.redoStack.pop()!;
        tab.edits = next.snapshot;
        tab.currentRevision = next.revision;
        tab.pageCount = tab.edits.pages.filter((p) => !p.deleted).length;
        tab.currentPage = Math.max(1, Math.min(tab.pageCount || 1, tab.currentPage));
        tab.isDirty = next.revision !== (tab.savedRevision ?? 0);
      });
    },

    clearSelection: () => {
      set((s) => {
        s.selectedAnnotationId = null;
        s.selectedTextEditId = null;
        s.selectedImageId = null;
        s.selectedSignatureId = null;
        s.selectedFormFieldId = null;
      });
    },

    selectAnnotation: (id) => {
      set((s) => {
        s.selectedAnnotationId = id;
        if (id) {
          s.selectedTextEditId = null;
          s.selectedImageId = null;
          s.selectedSignatureId = null;
          s.selectedFormFieldId = null;
        }
      });
    },

    selectTextEdit: (id) => {
      set((s) => {
        s.selectedTextEditId = id;
        if (id) {
          s.selectedAnnotationId = null;
          s.selectedImageId = null;
          s.selectedSignatureId = null;
          s.selectedFormFieldId = null;
        }
      });
    },

    selectImageItem: (id) => {
      set((s) => {
        s.selectedImageId = id;
        if (id) {
          s.selectedAnnotationId = null;
          s.selectedTextEditId = null;
          s.selectedSignatureId = null;
          s.selectedFormFieldId = null;
        }
      });
    },

    selectSignature: (id) => {
      set((s) => {
        s.selectedSignatureId = id;
        if (id) {
          s.selectedAnnotationId = null;
          s.selectedTextEditId = null;
          s.selectedImageId = null;
          s.selectedFormFieldId = null;
        }
      });
    },

    selectFormField: (id) => {
      set((s) => {
        s.selectedFormFieldId = id;
        if (id) {
          s.selectedAnnotationId = null;
          s.selectedTextEditId = null;
          s.selectedImageId = null;
          s.selectedSignatureId = null;
        }
      });
    },

    addAnnotation: (ann) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        edits.annotations.push({
          ...ann,
          pageUid: ann.pageUid || vis[ann.pageNumber - 1]?.uid,
        });
      });
      get().selectAnnotation(ann.id);
    },

    updateAnnotation: (id, patch, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          const item = edits.annotations.find((a) => a.id === id);
          if (item) Object.assign(item, patch);
        },
        { recordHistory }
      );
    },

    deleteAnnotation: (id) => {
      get().mutateActiveEdits((edits) => {
        const target = edits.annotations.find((a) => a.id === id);
        if (target?.nativeObjNum !== undefined) {
          if (!edits.deletedNativeAnnotIds) edits.deletedNativeAnnotIds = [];
          if (!edits.deletedNativeAnnotIds.includes(target.nativeObjNum)) {
            edits.deletedNativeAnnotIds.push(target.nativeObjNum);
          }
        }
        edits.annotations = edits.annotations.filter((a) => a.id !== id);
      });
      set((s) => {
        if (s.selectedAnnotationId === id) s.selectedAnnotationId = null;
      });
    },

    addTextEdit: (item) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        edits.textEdits.push({
          ...item,
          pageUid: item.pageUid || vis[item.pageNumber - 1]?.uid,
        });
      });
      get().selectTextEdit(item.id);
    },

    updateTextEdit: (id, patch, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          const target = edits.textEdits.find((t) => t.id === id);
          if (target) Object.assign(target, patch);
        },
        { recordHistory }
      );
    },

    deleteTextEdit: (id) => {
      get().mutateActiveEdits((edits) => {
        edits.textEdits = edits.textEdits.filter((t) => t.id !== id);
      });
      set((s) => {
        if (s.selectedTextEditId === id) s.selectedTextEditId = null;
      });
    },

    addImageItem: (item) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        edits.images.push({
          ...item,
          pageUid: item.pageUid || vis[item.pageNumber - 1]?.uid,
        });
      });
      get().selectImageItem(item.id);
    },

    updateImageItem: (id, patch, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          const target = edits.images.find((i) => i.id === id);
          if (target) Object.assign(target, patch);
        },
        { recordHistory }
      );
    },

    deleteImageItem: (id) => {
      get().mutateActiveEdits((edits) => {
        edits.images = edits.images.filter((i) => i.id !== id);
      });
      set((s) => {
        if (s.selectedImageId === id) s.selectedImageId = null;
      });
    },

    addFormField: (field) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        edits.formFields.push({
          ...field,
          pageUid: field.pageUid || vis[field.pageNumber - 1]?.uid,
        });
      });
      get().selectFormField(field.id);
    },

    updateFormField: (id, patch, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          const f = edits.formFields.find((item) => item.id === id);
          if (f) Object.assign(f, patch);
        },
        { recordHistory }
      );
    },

    deleteFormField: (id) => {
      get().mutateActiveEdits((edits) => {
        edits.formFields = edits.formFields.filter((item) => item.id !== id);
      });
      set((s) => {
        if (s.selectedFormFieldId === id) s.selectedFormFieldId = null;
      });
    },

    setNativeFormValue: (fieldName, value, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          edits.nativeFormValues[fieldName] = value;
        },
        { recordHistory }
      );
    },

    resetFormValues: () => {
      get().mutateActiveEdits((edits) => {
        edits.nativeFormValues = {};
        for (const f of edits.formFields) {
          f.value = f.type === 'checkbox' ? false : '';
        }
      });
    },

    saveSignatureToVault: (sig) => {
      let persisted = true;
      set((state) => {
        state.savedSignatures.unshift(sig);
        persisted = saveStoredJson(STORAGE_SIGNATURES_KEY, state.savedSignatures);
      });
      if (!persisted) {
        const lang = get().language;
        get().pushToast(
          lang === 'vi'
            ? 'Bộ nhớ trình duyệt đã đầy — không thể lưu thêm chữ ký vào kho cục bộ'
            : 'Local storage quota exceeded — unable to persist signature to vault',
          'amber'
        );
      }
    },

    deleteSignatureFromVault: (id) => {
      set((state) => {
        state.savedSignatures = state.savedSignatures.filter((s) => s.id !== id);
        saveStoredJson(STORAGE_SIGNATURES_KEY, state.savedSignatures);
      });
    },

    setActiveSignatureToPlace: (sig) => {
      set((state) => {
        state.activeSignatureToPlace = sig;
        if (sig) {
          state.mode = 'forms';
          state.activeTool = 'placeSignature';
        }
      });
    },

    addPlacedSignature: (sig) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        edits.signatures.push({
          ...sig,
          pageUid: sig.pageUid || vis[sig.pageNumber - 1]?.uid,
        });
      });
      get().selectSignature(sig.id);
    },

    updatePlacedSignature: (id, patch, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          const target = edits.signatures.find((s) => s.id === id);
          if (target) Object.assign(target, patch);
        },
        { recordHistory }
      );
    },

    deletePlacedSignature: (id) => {
      get().mutateActiveEdits((edits) => {
        edits.signatures = edits.signatures.filter((s) => s.id !== id);
      });
      set((s) => {
        if (s.selectedSignatureId === id) s.selectedSignatureId = null;
      });
    },

    addRedactionMark: (mark) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        edits.redactions.push({
          ...mark,
          pageUid: mark.pageUid || vis[mark.pageNumber - 1]?.uid,
        });
      });
    },

    addRedactionMarksBatch: (marks) => {
      if (marks.length === 0) return;
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        for (const m of marks) {
          edits.redactions.push({
            ...m,
            pageUid: m.pageUid || vis[m.pageNumber - 1]?.uid,
          });
        }
      });
    },

    restorePendingRedactionsClean: (tabId, marks) => {
      if (marks.length === 0) return;
      set((state) => {
        const tab = state.tabs.find((t) => t.id === tabId);
        if (!tab) return;
        const vis = tab.edits.pages.filter((p) => !p.deleted);
        for (const m of marks) {
          tab.edits.redactions.push({
            ...m,
            pageUid: vis[m.pageNumber - 1]?.uid,
          });
        }
      });
    },

    deleteRedactionMark: (id) => {
      get().mutateActiveEdits((edits) => {
        edits.redactions = edits.redactions.filter((r) => r.id !== id);
      });
    },

    clearAppliedRedactions: () => {
      get().mutateActiveEdits((edits) => {
        edits.redactions = [];
      });
    },

    addBookmark: (title, pageNumber, parentId) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        const newNode: CustomBookmark = {
          id: crypto.randomUUID(),
          title,
          pageNumber,
          pageUid: vis[pageNumber - 1]?.uid,
          children: [],
          isNative: false,
        };
        if (!parentId) {
          edits.bookmarks.push(newNode);
          return;
        }
        const insertUnder = (nodes: CustomBookmark[]): boolean => {
          for (const n of nodes) {
            if (n.id === parentId) {
              n.children.push(newNode);
              return true;
            }
            if (insertUnder(n.children)) return true;
          }
          return false;
        };
        if (!insertUnder(edits.bookmarks)) {
          edits.bookmarks.push(newNode);
        }
      });
    },

    renameBookmark: (id, title) => {
      const clean = title.trim();
      if (!clean) return;
      get().mutateActiveEdits((edits) => {
        const walk = (nodes: CustomBookmark[]) => {
          for (const n of nodes) {
            if (n.id === id) {
              n.title = clean;
              return;
            }
            walk(n.children);
          }
        };
        walk(edits.bookmarks);
      });
    },

    deleteBookmark: (id) => {
      get().mutateActiveEdits((edits) => {
        const filterTree = (nodes: CustomBookmark[]): CustomBookmark[] =>
          nodes
            .filter((n) => n.id !== id)
            .map((n) => ({ ...n, children: filterTree(n.children) }));
        edits.bookmarks = filterTree(edits.bookmarks);
      });
    },

    addAttachmentItem: (att) => {
      get().mutateActiveEdits((edits) => {
        edits.addedAttachments.push(att);
      });
    },

    removeAttachmentItem: (nameOrId, isAdded) => {
      get().mutateActiveEdits((edits) => {
        if (isAdded) {
          edits.addedAttachments = edits.addedAttachments.filter((a) => a.id !== nameOrId);
        } else if (!edits.removedAttachmentNames.includes(nameOrId)) {
          edits.removedAttachmentNames.push(nameOrId);
        }
      });
    },

    setPageCrop: (pageNumber, crop) => {
      get().mutateActiveEdits((edits) => {
        if (!crop) {
          delete edits.crops[pageNumber];
        } else {
          const vis = edits.pages.filter((p) => !p.deleted);
          edits.crops[pageNumber] = {
            ...crop,
            pageNumber,
            pageUid: crop.pageUid || vis[pageNumber - 1]?.uid,
          };
        }
      });
    },

    applyCropToPages: (crop, scope) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        vis.forEach((desc, idx) => {
          const pageNum = idx + 1;
          if (scope === 'odd' && pageNum % 2 === 0) return;
          if (scope === 'even' && pageNum % 2 === 1) return;
          edits.crops[pageNum] = {
            ...crop,
            pageNumber: pageNum,
            pageUid: desc.uid,
          };
        });
      });
    },

    setWatermark: (config, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          Object.assign(edits.watermark, config);
        },
        { recordHistory }
      );
    },

    setHeaderFooter: (config, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          Object.assign(edits.headerFooter, config);
        },
        { recordHistory }
      );
    },

    setMetadata: (meta, recordHistory = true) => {
      get().mutateActiveEdits(
        (edits) => {
          Object.assign(edits.metadata, meta);
        },
        { recordHistory }
      );
    },

    setOcrPageResult: (pageNumber, result) => {
      get().mutateActiveEdits((edits) => {
        const vis = edits.pages.filter((p) => !p.deleted);
        edits.ocrLayers[pageNumber] = {
          ...result,
          pageNumber,
          pageUid: result.pageUid || vis[pageNumber - 1]?.uid,
        };
      });
    },

    replaceDocumentBytesAfterSave: (tabId, newBytes, opts) => {
      set((state) => {
        const tab = state.tabs.find((t) => t.id === tabId);
        if (!tab) return;
        tab.bytes = newBytes;
        tab.byteVersion += 1;
        const markClean = opts?.markClean !== false;
        if (markClean) {
          tab.isDirty = false;
          tab.savedRevision = tab.currentRevision ?? 0;
          tab.lastSavedAt = Date.now();
        }
        if (opts?.filePath !== undefined) tab.filePath = opts.filePath;
        if (opts?.fileHandle !== undefined) tab.fileHandle = opts.fileHandle;
        if (opts?.name) tab.name = opts.name;
        if (opts?.diskLastModified !== undefined) tab.diskLastModified = opts.diskLastModified;
        if (opts?.password !== undefined) {
          tab.password = opts.password === null ? undefined : opts.password;
        }
        if (opts?.resetEdits && opts.newPages) {
          const prevMeta = {
            ...tab.edits.metadata,
            fileSizeBytes: newBytes.byteLength,
            isEncrypted:
              opts.isEncryptedOverride !== undefined
                ? opts.isEncryptedOverride
                : opts.password === null
                ? false
                : tab.edits.metadata.isEncrypted,
          };
          const prevBookmarks = tab.edits.bookmarks;
          tab.edits = createEmptyEdits(opts.newPages, prevMeta, prevBookmarks);
          if (opts.newAnnotations) {
            tab.edits.annotations = opts.newAnnotations;
          }
          tab.pageCount = opts.newPages.length;
          tab.currentPage = Math.max(1, Math.min(tab.pageCount || 1, tab.currentPage));
          tab.undoStack = [];
          tab.redoStack = [];
          tab.savedRevision = 0;
          tab.currentRevision = 0;
          tab.isDirty = !markClean;
        } else {
          tab.edits.metadata.fileSizeBytes = newBytes.byteLength;
          if (opts?.isEncryptedOverride !== undefined) {
            tab.edits.metadata.isEncrypted = opts.isEncryptedOverride;
          }
        }
      });
    },

    setSearchOptions: (patch) => {
      set((state) => {
        if (patch.query !== undefined) state.searchQuery = patch.query;
        if (patch.caseSensitive !== undefined) state.searchCaseSensitive = patch.caseSensitive;
        if (patch.wholeWord !== undefined) state.searchWholeWord = patch.wholeWord;
        if (patch.regex !== undefined) state.searchRegex = patch.regex;
        state.searchRegexError = null;
      });
    },

    setSearchRegexError: (err) => {
      set((state) => {
        state.searchRegexError = err;
      });
    },

    setSearchMatches: (matches) => {
      set((state) => {
        state.searchMatches = matches;
        state.activeSearchMatchIndex = 0;
      });
    },

    setActiveSearchMatchIndex: (idx) => {
      set((state) => {
        if (state.searchMatches.length === 0) {
          state.activeSearchMatchIndex = 0;
          return;
        }
        state.activeSearchMatchIndex =
          ((idx % state.searchMatches.length) + state.searchMatches.length) %
          state.searchMatches.length;
      });
    },

    pushToast: (message, tone = 'cyan') => {
      const id = crypto.randomUUID();
      set((state) => {
        state.toasts.push({ id, message, tone });
      });
      setTimeout(() => {
        get().dismissToast(id);
      }, 3800);
    },

    dismissToast: (id) => {
      set((state) => {
        state.toasts = state.toasts.filter((t) => t.id !== id);
      });
    },
  }))
);

export function useActiveTab(): OpenDocumentTab | null {
  return useWorkspaceStore((s) => s.tabs.find((t) => t.id === s.activeTabId) || null);
}
