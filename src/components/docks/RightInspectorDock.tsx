import React, { useEffect, useRef, useState } from 'react';
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  ChevronDown,
  ChevronUp,
  CopyPlus,
  Download,
  FileText,
  ImagePlus,
  Lock,
  PanelRightClose,
  PanelRightOpen,
  Play,
  RotateCcw,
  ScanText,
  Search,
  ShieldAlert,
  ShieldCheck,
  ShieldX,
  Sliders,
  Trash2,
  Upload,
  User,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import {
  exportFormDataToJson,
  getOrLoadPdfProxy,
  openPdfSourceAsTab,
} from '@/services/pdf/documentActions';
import { searchInDocument } from '@/services/pdf/pdfRenderService';
import { serializeEditedPdf } from '@/services/pdf/pdfSerializer';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import { FontPicker } from '@/components/common/FontPicker';
import {
  InspectorSection,
  ObsidianSlider,
  ObsidianSwitch,
} from '@/components/common/StudioControls';
import type {
  DigitalSignatureVerification,
  MeasureUnit,
  PaperTheme,
  RedactionMark,
  RightDockTab,
} from '@/types/pdf';

interface RightInspectorDockProps {
  onJumpToPage: (page: number) => void;
}

const SWATCHES = [
  '#D4933E',
  '#6F84A3',
  '#F59E0B',
  '#10B981',
  '#F43F5E',
  '#A855F7',
  '#1C1916',
  '#E2E8F0',
];

const STAMP_PRESETS = [
  { id: 'APPROVED', label: 'ĐÃ DUYỆT / APPROVED', color: '#10B981' },
  { id: 'CONFIDENTIAL', label: 'MẬT / CONFIDENTIAL', color: '#F43F5E' },
  { id: 'DRAFT', label: 'BẢN NHÁP / DRAFT', color: '#F59E0B' },
  { id: 'URGENT', label: 'KHẨN / URGENT', color: '#EF4444' },
  { id: 'VERIFIED', label: 'ĐÃ XÁC THỰC', color: '#B6711C' },
];

const REGEX_PATTERNS: Array<{ id: string; pattern: string }> = [
  { id: 'email', pattern: '[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\\.[a-zA-Z]{2,}' },
  { id: 'phone', pattern: '(?:\\+84|0)(?:3|5|7|8|9)\\d{8}' },
  { id: 'cccd', pattern: '\\b\\d{12}\\b' },
  { id: 'card', pattern: '\\b(?:\\d{4}[- ]?){3}\\d{4}\\b' },
];

function formatFileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
}

export const RightInspectorDock: React.FC<RightInspectorDockProps> = ({ onJumpToPage }) => {
  const { t, lang } = useTranslation();
  const activeTab = useActiveTab();

  const rightDockOpen = useWorkspaceStore((s) => s.rightDockOpen);
  const rightDockTab = useWorkspaceStore((s) => s.rightDockTab);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const mode = useWorkspaceStore((s) => s.mode);
  const activeTool = useWorkspaceStore((s) => s.activeTool);
  const toolStyle = useWorkspaceStore((s) => s.toolStyle);
  const paperTheme = useWorkspaceStore((s) => s.paperTheme);
  const setPaperTheme = useWorkspaceStore((s) => s.setPaperTheme);
  const setPresentationMode = useWorkspaceStore((s) => s.setPresentationMode);
  const authorName = useWorkspaceStore((s) => s.authorName);
  const setAuthorName = useWorkspaceStore((s) => s.setAuthorName);

  const selectedAnnotationId = useWorkspaceStore((s) => s.selectedAnnotationId);
  const selectedTextEditId = useWorkspaceStore((s) => s.selectedTextEditId);
  const selectedImageId = useWorkspaceStore((s) => s.selectedImageId);
  const selectedSignatureId = useWorkspaceStore((s) => s.selectedSignatureId);
  const selectedFormFieldId = useWorkspaceStore((s) => s.selectedFormFieldId);

  const pushUndoCheckpoint = useWorkspaceStore((s) => s.pushUndoCheckpoint);
  const updateToolStyle = useWorkspaceStore((s) => s.updateToolStyle);
  const updateAnnotation = useWorkspaceStore((s) => s.updateAnnotation);
  const deleteAnnotation = useWorkspaceStore((s) => s.deleteAnnotation);
  const addTextEdit = useWorkspaceStore((s) => s.addTextEdit);
  const updateTextEdit = useWorkspaceStore((s) => s.updateTextEdit);
  const deleteTextEdit = useWorkspaceStore((s) => s.deleteTextEdit);
  const updateImageItem = useWorkspaceStore((s) => s.updateImageItem);
  const deleteImageItem = useWorkspaceStore((s) => s.deleteImageItem);
  const updatePlacedSignature = useWorkspaceStore((s) => s.updatePlacedSignature);
  const deletePlacedSignature = useWorkspaceStore((s) => s.deletePlacedSignature);
  const updateFormField = useWorkspaceStore((s) => s.updateFormField);
  const deleteFormField = useWorkspaceStore((s) => s.deleteFormField);
  const setNativeFormValue = useWorkspaceStore((s) => s.setNativeFormValue);
  const resetFormValues = useWorkspaceStore((s) => s.resetFormValues);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);

  const searchQuery = useWorkspaceStore((s) => s.searchQuery);
  const searchCaseSensitive = useWorkspaceStore((s) => s.searchCaseSensitive);
  const searchWholeWord = useWorkspaceStore((s) => s.searchWholeWord);
  const searchRegex = useWorkspaceStore((s) => s.searchRegex);
  const searchRegexError = useWorkspaceStore((s) => s.searchRegexError);
  const searchMatches = useWorkspaceStore((s) => s.searchMatches);
  const activeSearchMatchIndex = useWorkspaceStore((s) => s.activeSearchMatchIndex);
  const setSearchOptions = useWorkspaceStore((s) => s.setSearchOptions);
  const setSearchRegexError = useWorkspaceStore((s) => s.setSearchRegexError);
  const setSearchMatches = useWorkspaceStore((s) => s.setSearchMatches);
  const setActiveSearchMatchIndex = useWorkspaceStore((s) => s.setActiveSearchMatchIndex);

  const addRedactionMarksBatch = useWorkspaceStore((s) => s.addRedactionMarksBatch);
  const deleteRedactionMark = useWorkspaceStore((s) => s.deleteRedactionMark);
  const clearAppliedRedactions = useWorkspaceStore((s) => s.clearAppliedRedactions);
  const pushToast = useWorkspaceStore((s) => s.pushToast);

  const [searching, setSearching] = useState(false);
  const [redacting, setRedacting] = useState(false);
  const [rasterBurnRedaction, setRasterBurnRedaction] = useState(true);
  const searchInputRef = useRef<HTMLInputElement>(null);
  const searchAbortRef = useRef<AbortController | null>(null);

  useEffect(() => {
    return () => {
      searchAbortRef.current?.abort();
    };
  }, []);

  useEffect(() => {
    const onFocusSearch = () => {
      window.setTimeout(() => {
        searchInputRef.current?.focus();
        searchInputRef.current?.select();
      }, 20);
    };
    window.addEventListener('minpdf-focus-search', onFocusSearch);
    return () => window.removeEventListener('minpdf-focus-search', onFocusSearch);
  }, []);

  const [digitalSigs, setDigitalSigs] = useState<DigitalSignatureVerification[]>([]);

  useEffect(() => {
    if (!activeTab) {
      setDigitalSigs([]);
      return;
    }
    let cancelled = false;
    void import('@/services/pdf/digitalSignatureService')
      .then(({ verifyPdfDigitalSignaturesAsync }) =>
        verifyPdfDigitalSignaturesAsync(activeTab.bytes, activeTab.password)
      )
      .then((sigs) => {
        if (!cancelled) setDigitalSigs(sigs);
      })
      .catch(() => {
        if (!cancelled) setDigitalSigs([]);
      });
    return () => {
      cancelled = true;
    };
  }, [activeTab?.id, activeTab?.byteVersion, activeTab?.bytes, activeTab?.password]);

  if (!activeTab) return null;

  const selectedTextObj =
    activeTab.edits.textEdits.find((item) => item.id === selectedTextEditId) || null;
  const selectedAnnObj =
    activeTab.edits.annotations.find(
      (item) => item.id === selectedAnnotationId && !item.isNativeImported
    ) || null;
  const selectedImgObj =
    activeTab.edits.images.find((item) => item.id === selectedImageId) || null;
  const selectedSigObj =
    activeTab.edits.signatures.find((item) => item.id === selectedSignatureId) || null;
  const selectedFormObj =
    activeTab.edits.formFields.find((item) => item.id === selectedFormFieldId) || null;

  // Strictly Contextual Visibility Predicates
  const isTextContext =
    Boolean(selectedTextObj) || activeTool === 'addText' || activeTool === 'editText';
  const isStampContext = activeTool === 'stamp';
  const isMeasureContext = activeTool.startsWith('measure');
  const isFormContext =
    mode === 'forms' || Boolean(selectedFormObj) || activeTool.startsWith('form');
  const isDrawingContext =
    Boolean(selectedAnnObj) ||
    [
      'highlight',
      'underline',
      'squiggly',
      'strikethrough',
      'ink',
      'highlighterInk',
      'rect',
      'ellipse',
      'arrow',
      'line',
      'polygon',
      'note',
      'callout',
    ].includes(activeTool);
  const hasSelectedObject = Boolean(
    selectedTextObj || selectedAnnObj || selectedImgObj || selectedSigObj || selectedFormObj
  );
  const isReadOverviewContext =
    !hasSelectedObject &&
    !isTextContext &&
    !isStampContext &&
    !isMeasureContext &&
    !isFormContext &&
    !isDrawingContext &&
    activeTool !== 'crop' &&
    activeTool !== 'redactArea';

  const applyStylePatch = (patch: Partial<typeof toolStyle>, recordHistory = true) => {
    updateToolStyle(patch);

    if (selectedAnnObj) {
      const annPatch: Record<string, unknown> = {};
      if (patch.strokeColor !== undefined) annPatch.color = patch.strokeColor;
      if (patch.fillColor !== undefined) annPatch.fillColor = patch.fillColor;
      if (patch.strokeWidth !== undefined) annPatch.strokeWidth = patch.strokeWidth;
      if (patch.opacity !== undefined) annPatch.opacity = patch.opacity;
      if (patch.dashed !== undefined) annPatch.dashed = patch.dashed;
      if (Object.keys(annPatch).length > 0) {
        updateAnnotation(selectedAnnObj.id, annPatch, recordHistory);
      }
    }

    if (selectedTextEditId) {
      const textPatch: Record<string, unknown> = {};
      if (patch.textColor !== undefined) textPatch.color = patch.textColor;
      if (patch.fontFamily !== undefined) textPatch.fontFamily = patch.fontFamily;
      if (patch.fontSize !== undefined) textPatch.fontSize = patch.fontSize;
      if (patch.bold !== undefined) textPatch.bold = patch.bold;
      if (patch.italic !== undefined) textPatch.italic = patch.italic;
      if (patch.underline !== undefined) textPatch.underline = patch.underline;
      if (patch.strikethrough !== undefined) textPatch.strikethrough = patch.strikethrough;
      if (patch.align !== undefined) textPatch.align = patch.align;
      if (patch.lineHeight !== undefined) textPatch.lineHeight = patch.lineHeight;
      if (patch.letterSpacing !== undefined) textPatch.letterSpacing = patch.letterSpacing;
      if (patch.textTransform !== undefined) textPatch.textTransform = patch.textTransform;
      if (patch.textBackgroundColor !== undefined)
        textPatch.backgroundColor = patch.textBackgroundColor;
      if (patch.textBorderColor !== undefined) textPatch.borderColor = patch.textBorderColor;
      if (patch.textBorderWidth !== undefined) textPatch.borderWidth = patch.textBorderWidth;
      if (patch.textPadding !== undefined) textPatch.padding = patch.textPadding;
      if (patch.textRotation !== undefined) textPatch.rotation = patch.textRotation;
      if (patch.opacity !== undefined) textPatch.opacity = patch.opacity;
      if (Object.keys(textPatch).length > 0) {
        updateTextEdit(selectedTextEditId, textPatch, recordHistory);
      }
    }
  };

  const handleRunSearch = async () => {
    searchAbortRef.current?.abort();
    if (!searchQuery.trim()) {
      setSearchMatches([]);
      setSearchRegexError(null);
      return;
    }
    const controller = new AbortController();
    searchAbortRef.current = controller;
    setSearching(true);
    try {
      const doc = await getOrLoadPdfProxy(activeTab);
      const res = await searchInDocument(doc, activeTab.edits.pages, searchQuery, {
        caseSensitive: searchCaseSensitive,
        wholeWord: searchWholeWord,
        regex: searchRegex,
        ocrLayers: activeTab.edits.ocrLayers,
        textEdits: activeTab.edits.textEdits,
        signal: controller.signal,
      });
      if (controller.signal.aborted) return;
      setSearchRegexError(res.regexError);
      setSearchMatches(res.matches);
      if (res.matches.length > 0) {
        onJumpToPage(res.matches[0].pageNumber);
      }
    } finally {
      if (searchAbortRef.current === controller) {
        setSearching(false);
      }
    }
  };

  const handleMarkSearchMatchesForRedaction = () => {
    const marks: RedactionMark[] = searchMatches.flatMap((m) =>
      m.rects.map((rect) => ({
        id: crypto.randomUUID(),
        pageNumber: m.pageNumber,
        rect,
        overlayText: toolStyle.redactionOverlayText || '[MẬT]',
        fillColor: toolStyle.redactionFillColor || '#141210',
        textColor: '#E2E8F0',
        matchedText: m.text,
      }))
    );
    addRedactionMarksBatch(marks);
    setRightDock(true, 'security');
    pushToast(
      lang === 'vi'
        ? `+${marks.length} vùng đánh dấu che mật`
        : `+${marks.length} redaction marks`,
      'amber'
    );
  };

  const handleRegexAutoScan = async (pattern: string) => {
    const doc = await getOrLoadPdfProxy(activeTab);
    const { matches } = await searchInDocument(doc, activeTab.edits.pages, pattern, {
      caseSensitive: false,
      wholeWord: false,
      regex: true,
      ocrLayers: activeTab.edits.ocrLayers,
      textEdits: activeTab.edits.textEdits,
    });
    const marks: RedactionMark[] = matches.flatMap((m) =>
      m.rects.map((rect) => ({
        id: crypto.randomUUID(),
        pageNumber: m.pageNumber,
        rect,
        overlayText: toolStyle.redactionOverlayText || '[MẬT]',
        fillColor: toolStyle.redactionFillColor || '#141210',
        textColor: '#E2E8F0',
        matchedText: m.text,
      }))
    );
    addRedactionMarksBatch(marks);
    pushToast(
      marks.length > 0 ? `+${marks.length} ${t.docks.matchesFound}` : t.docks.noMatches,
      marks.length > 0 ? 'amber' : 'cyan'
    );
  };

  const handleApplyPermanentRedactions = async () => {
    if (activeTab.edits.redactions.length === 0) return;
    setRedacting(true);
    try {
      const redactedBytes = await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
        password: activeTab.password,
        applyRedactionsPermanently: true,
        rasterBurnRedactedPages: rasterBurnRedaction,
        flattenForms: true,
      });
      const outName = activeTab.name.replace(/\.pdf$/i, '') + '_redacted.pdf';
      const result = await getPlatformBridge().savePdfAs(outName, redactedBytes);
      if (result.success) {
        clearAppliedRedactions();
        await openPdfSourceAsTab(
          {
            name: result.fileName || outName,
            filePath: result.filePath,
            fileHandle: result.fileHandle,
            bytes: redactedBytes,
            lastModified: Date.now(),
          },
          activeTab.password
        );
        pushToast(t.notifications.redactionApplied, 'emerald');
      }
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setRedacting(false);
    }
  };

  const handleExportFormJson = async () => {
    try {
      const json = exportFormDataToJson(activeTab);
      const saved = await getPlatformBridge().saveBinaryFile(
        `${activeTab.name.replace(/\.pdf$/i, '')}_form_data.json`,
        new TextEncoder().encode(json),
        'application/json'
      );
      if (saved) pushToast(t.notifications.savedSuccess, 'emerald');
    } catch (err) {
      pushToast(String(err), 'rose');
    }
  };

  const handleImportFormJson = () => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = 'application/json,.json';
    input.onchange = async () => {
      const file = input.files?.[0];
      if (!file) return;
      try {
        const parsed = JSON.parse(await file.text()) as {
          nativeFormValues?: Record<string, string | boolean>;
          customFormValues?: Record<string, string | boolean>;
        };
        if (parsed.nativeFormValues) {
          for (const [k, v] of Object.entries(parsed.nativeFormValues)) {
            setNativeFormValue(k, v);
          }
        }
        if (parsed.customFormValues) {
          for (const f of activeTab.edits.formFields) {
            if (f.name in parsed.customFormValues) {
              updateFormField(f.id, { value: parsed.customFormValues[f.name] });
            }
          }
        }
        pushToast(lang === 'vi' ? 'Đã nhập dữ liệu biểu mẫu' : 'Imported form data', 'emerald');
      } catch {
        pushToast(
          lang === 'vi' ? 'Tệp JSON biểu mẫu không hợp lệ' : 'Invalid form JSON file',
          'rose'
        );
      }
    };
    input.click();
  };

  const handleUploadStampImage = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      updateToolStyle({ stampImageDataUrl: String(reader.result || '') });
    };
    reader.readAsDataURL(file);
  };

  const dockTabs: Array<{ id: RightDockTab; label: string; icon: React.ReactNode; badge?: number }> =
    [
      {
        id: 'search',
        label: t.docks.search,
        icon: <Search className="w-3.5 h-3.5" />,
        badge: searchMatches.length || undefined,
      },
      {
        id: 'properties',
        label: t.docks.properties,
        icon: <Sliders className="w-3.5 h-3.5" />,
      },
      {
        id: 'security',
        label: t.docks.security,
        icon: <ShieldAlert className="w-3.5 h-3.5" />,
        badge: activeTab.edits.redactions.length + digitalSigs.length || undefined,
      },
      {
        id: 'ocr',
        label: t.docks.ocr,
        icon: <ScanText className="w-3.5 h-3.5" />,
        badge: Object.keys(activeTab.edits.ocrLayers).length || undefined,
      },
    ];

  const activeDockMeta = dockTabs.find((d) => d.id === rightDockTab);
  const totalVisiblePages =
    activeTab.edits.pages.filter((p) => !p.deleted).length || activeTab.pageCount;

  const regexLabels: Record<string, string> = {
    email: t.security.regexEmail,
    phone: t.security.regexPhone,
    cccd: t.security.regexIdCard,
    card: t.security.regexCard,
  };

  const paperThemes: Array<{ id: PaperTheme; label: string; dot: string }> = [
    { id: 'original', label: lang === 'vi' ? 'Gốc' : 'Light', dot: '#F8FAFC' },
    { id: 'obsidian', label: 'Obsidian', dot: '#0B1120' },
    { id: 'sepia', label: 'Sepia', dot: '#2A2218' },
    { id: 'slate', label: 'Slate', dot: '#1E293B' },
  ];

  const activeStrokeColor = selectedAnnObj?.color ?? toolStyle.strokeColor;
  const activeStrokeWidth = selectedAnnObj?.strokeWidth ?? toolStyle.strokeWidth;
  const activeOpacity = selectedAnnObj?.opacity ?? selectedTextObj?.opacity ?? toolStyle.opacity;
  const activeDashed = selectedAnnObj?.dashed ?? toolStyle.dashed;
  const hasCollapsedNotification =
    searchMatches.length > 0 || activeTab.edits.redactions.length > 0;

  // Collapsed State: Single Minimal Edge Toggle
  if (!rightDockOpen) {
    return (
      <div
        data-inspector-dock="true"
        className="absolute right-3 top-2.5 z-30 pointer-events-auto animate-glass-in"
      >
        <button
          onClick={() => setRightDock(true)}
          title={lang === 'vi' ? 'Mở thanh thuộc tính' : 'Open Inspector'}
          aria-label={lang === 'vi' ? 'Mở thanh thuộc tính' : 'Open Inspector'}
          className="glass-island w-9 h-9 rounded-xl flex items-center justify-center text-[#94A3B8] hover:text-[#F8FAFC] relative transition"
        >
          <PanelRightOpen className="w-4 h-4" />
          {hasCollapsedNotification && (
            <span className="absolute top-1.5 right-1.5 w-1.5 h-1.5 rounded-full bg-[var(--accent-primary)]" />
          )}
        </button>
      </div>
    );
  }

  return (
    <aside
      data-inspector-dock="true"
      className="relative z-30 flex items-stretch pr-3 py-2.5 shrink-0 h-full pointer-events-none"
    >
      {/* Unified Single-Layer Floating Inspector Drawer */}
      <div className="glass-island rounded-[22px] w-[292px] h-full flex flex-col overflow-hidden pointer-events-auto animate-glass-in">
        {/* Integrated Segmented Tab Header */}
        <div className="p-2.5 pb-2 border-b border-white/[0.06] space-y-2 shrink-0">
          <div className="flex items-center gap-1.5">
            <button
              onClick={() => setRightDock(false)}
              title={lang === 'vi' ? 'Thu gọn thanh phải' : 'Collapse Inspector'}
              className="glass-ghost-btn w-7 h-7 rounded-lg shrink-0"
            >
              <PanelRightClose className="w-3.5 h-3.5" />
            </button>
            <div className="glass-segmented rounded-xl flex-1 grid grid-cols-4">
              {dockTabs.map((item) => {
                const isActive = rightDockTab === item.id;
                return (
                  <button
                    key={item.id}
                    data-active={isActive}
                    onClick={() => setRightDock(true, item.id)}
                    title={item.label}
                    aria-label={item.label}
                    className="glass-ghost-btn relative h-7 rounded-[8px]"
                  >
                    <span className={isActive ? 'text-[var(--accent-primary)]' : 'text-current'}>
                      {item.icon}
                    </span>
                    {item.badge !== undefined && item.badge > 0 && (
                      <span className="absolute top-1 right-1 w-1.5 h-1.5 rounded-full bg-[var(--accent-primary)]" />
                    )}
                  </button>
                );
              })}
            </div>
          </div>

          <div className="flex items-center justify-between px-1">
            <div className="flex items-center gap-1.5 min-w-0">
              <h3 className="text-[11px] font-semibold uppercase tracking-[0.12em] text-[#CBD5E1] truncate">
                {activeDockMeta?.label}
              </h3>
              {activeDockMeta?.badge !== undefined && (
                <span className="px-1.5 py-0.5 rounded-full bg-white/[0.06] text-[10px] font-mono tabular-nums text-[#94A3B8]">
                  {activeDockMeta.badge}
                </span>
              )}
            </div>
            {rightDockTab === 'properties' && (
              <span className="text-[10px] text-[var(--accent-primary)] font-medium truncate max-w-[130px]">
                {t.tools[activeTool]}
              </span>
            )}
          </div>
        </div>

        {/* Scrollable Inspector Body */}
        <div className="flex-1 overflow-y-auto p-3 flex flex-col gap-3">
          {/* ================= SEARCH INSPECTOR ================= */}
          {rightDockTab === 'search' && (
            <>
              <form
                onSubmit={(e) => {
                  e.preventDefault();
                  handleRunSearch();
                }}
                className="flex flex-col gap-2"
              >
                <div className="obsidian-input rounded-xl px-2.5 py-1.5 flex items-center gap-2">
                  <Search className="w-3.5 h-3.5 text-[#64748B] shrink-0" />
                  <input
                    ref={searchInputRef}
                    value={searchQuery}
                    onChange={(e) => setSearchOptions({ query: e.target.value })}
                    placeholder={t.docks.searchPlaceholder}
                    className="w-full bg-transparent text-xs text-[#F1F5F9] placeholder:text-[#64748B] focus:outline-none"
                  />
                </div>
                {searchRegexError && (
                  <div className="rounded-xl bg-rose-500/12 border border-rose-500/30 px-2.5 py-1.5 text-[11px] text-rose-300 font-mono">
                    Regex: {searchRegexError}
                  </div>
                )}
                <div className="flex items-center justify-between gap-1.5">
                  <div className="glass-segmented rounded-lg">
                    <button
                      type="button"
                      data-active={searchCaseSensitive}
                      onClick={() => setSearchOptions({ caseSensitive: !searchCaseSensitive })}
                      className="glass-ghost-btn px-2 py-0.5 rounded-md text-[10px] font-mono"
                      title={t.docks.caseSensitive}
                    >
                      Aa
                    </button>
                    <button
                      type="button"
                      data-active={searchWholeWord}
                      onClick={() => setSearchOptions({ wholeWord: !searchWholeWord })}
                      className="glass-ghost-btn px-2 py-0.5 rounded-md text-[10px] font-mono"
                      title={t.docks.wholeWord}
                    >
                      W
                    </button>
                    <button
                      type="button"
                      data-active={searchRegex}
                      onClick={() => setSearchOptions({ regex: !searchRegex })}
                      className="glass-ghost-btn px-2 py-0.5 rounded-md text-[10px] font-mono"
                      title={t.docks.useRegex}
                    >
                      .*
                    </button>
                  </div>
                  <button
                    type="submit"
                    disabled={searching}
                    className="glass-cta-btn h-7 px-3 rounded-lg text-xs"
                  >
                    {searching ? '...' : t.docks.search}
                  </button>
                </div>
              </form>

              {searchMatches.length > 0 && (
                <>
                  <div className="flex items-center justify-between text-xs text-[#94A3B8]">
                    <span className="font-mono tabular-nums">
                      {activeSearchMatchIndex + 1} / {searchMatches.length} {t.docks.matchesFound}
                    </span>
                    <div className="flex items-center gap-0.5">
                      <button
                        onClick={() => {
                          const nextIdx =
                            (activeSearchMatchIndex - 1 + searchMatches.length) %
                            searchMatches.length;
                          setActiveSearchMatchIndex(nextIdx);
                          onJumpToPage(searchMatches[nextIdx].pageNumber);
                        }}
                        className="glass-ghost-btn w-6 h-6 rounded-md"
                      >
                        <ChevronUp className="w-3.5 h-3.5" />
                      </button>
                      <button
                        onClick={() => {
                          const nextIdx = (activeSearchMatchIndex + 1) % searchMatches.length;
                          setActiveSearchMatchIndex(nextIdx);
                          onJumpToPage(searchMatches[nextIdx].pageNumber);
                        }}
                        className="glass-ghost-btn w-6 h-6 rounded-md"
                      >
                        <ChevronDown className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>

                  <button
                    onClick={handleMarkSearchMatchesForRedaction}
                    className="glass-pill-btn w-full py-1.5 px-3 rounded-xl text-[11.5px] border-rose-500/35 text-rose-300 hover:!bg-rose-500/15"
                  >
                    <ShieldAlert className="w-3.5 h-3.5" />
                    <span>{t.docks.markAllForRedaction}</span>
                  </button>

                  <div className="flex flex-col gap-1.5">
                    {searchMatches.map((m, idx) => (
                      <button
                        key={m.id}
                        onClick={() => {
                          setActiveSearchMatchIndex(idx);
                          onJumpToPage(m.pageNumber);
                        }}
                        className={`text-left rounded-xl p-2.5 text-xs border ${
                          idx === activeSearchMatchIndex
                            ? 'bg-[var(--accent-primary-bg)] border-[var(--border-accent)] text-[var(--chrome-platinum)]'
                            : 'bg-[var(--surface-subtle)] border-[var(--border-hairline)] text-[var(--chrome-secondary)] hover:bg-[var(--surface-hover)] hover:border-[var(--border-strong)]'
                        }`}
                      >
                        <div className="flex items-center justify-between text-[10px] font-mono tabular-nums text-[var(--accent-primary)] mb-0.5">
                          <span>
                            {t.app.page} {m.pageNumber}
                            {m.source && m.source !== 'pdf' && (
                              <span className="ml-1.5 px-1 rounded bg-[var(--accent-primary-bg)] uppercase">
                                {m.source}
                              </span>
                            )}
                          </span>
                          <span>#{idx + 1}</span>
                        </div>
                        <div className="line-clamp-2">{m.snippet}</div>
                      </button>
                    ))}
                  </div>
                </>
              )}
            </>
          )}

          {/* ================= STRICTLY CONTEXTUAL PROPERTIES ================= */}
          {rightDockTab === 'properties' && (
            <>
              {/* 1. Pure Reading Mode Overview (Zero Drawing/Font Clutter!) */}
              {isReadOverviewContext && (
                <>
                  <div className="rounded-2xl bg-white/[0.025] border border-white/[0.06] p-3.5 space-y-3">
                    <div className="flex items-start gap-2.5">
                      <div className="w-8 h-8 rounded-xl bg-white/[0.05] border border-white/[0.08] flex items-center justify-center shrink-0">
                        <FileText className="w-4 h-4 text-[var(--accent-primary)]" />
                      </div>
                      <div className="min-w-0">
                        <div className="text-xs font-semibold text-[#F8FAFC] truncate">
                          {activeTab.name}
                        </div>
                        <div className="text-[11px] font-mono tabular-nums text-[#64748B] mt-0.5">
                          {totalVisiblePages} {t.app.pages} •{' '}
                          {formatFileSize(activeTab.bytes.byteLength)}
                        </div>
                      </div>
                    </div>

                    <div className="grid grid-cols-2 gap-1.5 pt-1 border-t border-white/[0.06]">
                      <div className="rounded-xl bg-white/[0.02] px-2.5 py-2">
                        <div className="text-[10px] text-[#64748B] uppercase tracking-wider">
                          {lang === 'vi' ? 'Chú thích' : 'Annotations'}
                        </div>
                        <div className="text-sm font-semibold font-mono tabular-nums text-[#F1F5F9] mt-0.5">
                          {activeTab.edits.annotations.length}
                        </div>
                      </div>
                      <div className="rounded-xl bg-white/[0.02] px-2.5 py-2">
                        <div className="text-[10px] text-[#64748B] uppercase tracking-wider">
                          {lang === 'vi' ? 'Tỷ lệ xem' : 'Zoom'}
                        </div>
                        <div className="text-sm font-semibold font-mono tabular-nums text-[var(--accent-primary)] mt-0.5">
                          {Math.round(activeTab.zoom * 100)}%
                        </div>
                      </div>
                    </div>
                  </div>

                  {/* Quick Paper Theme Switcher */}
                  <InspectorSection title={t.view.paperTheme} defaultOpen>
                    <div className="grid grid-cols-2 gap-1.5">
                      {paperThemes.map((pt) => (
                        <button
                          key={pt.id}
                          data-active={paperTheme === pt.id}
                          onClick={() => setPaperTheme(pt.id)}
                          className="glass-pill-btn justify-start px-2.5 py-1.5 rounded-xl text-[11.5px]"
                        >
                          <span
                            className="w-3 h-3 rounded-full border border-[var(--border-strong)] shrink-0"
                            style={{ backgroundColor: pt.dot }}
                          />
                          <span className="truncate">{pt.label}</span>
                        </button>
                      ))}
                    </div>
                  </InspectorSection>

                  {/* Quick Reading Actions */}
                  <div className="grid grid-cols-1 gap-1.5">
                    <button
                      onClick={() => setPresentationMode(true)}
                      className="glass-pill-btn justify-start px-3 py-2 rounded-xl text-xs"
                    >
                      <Play className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                      <span>{t.app.presentation} (F5)</span>
                    </button>
                    <button
                      onClick={() => setActiveModal('security')}
                      className="glass-pill-btn justify-start px-3 py-2 rounded-xl text-xs"
                    >
                      <Lock className="w-3.5 h-3.5 text-[#94A3B8]" />
                      <span>{t.security.title}</span>
                    </button>
                  </div>
                </>
              )}

              {/* Contextual Action Tip for Focused Tools */}
              {['editText', 'addText', 'crop', 'redactArea'].includes(activeTool) && (
                <div className="rounded-2xl bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] px-3 py-2.5 text-[11px] text-[var(--chrome-secondary)] leading-relaxed">
                  {activeTool === 'editText' && t.props.editTextHint}
                  {activeTool === 'addText' && t.props.addTextHint}
                  {activeTool === 'crop' && t.props.cropHint}
                  {activeTool === 'redactArea' && t.props.redactHint}
                </div>
              )}

              {/* 2. Selected Image Inspector */}
              {selectedImgObj && (
                <InspectorSection
                  title={lang === 'vi' ? 'Ảnh đang chọn' : 'Selected Image'}
                  defaultOpen
                  rightSlot={
                    <button
                      onClick={() => deleteImageItem(selectedImgObj.id)}
                      className="glass-ghost-btn w-6 h-6 rounded-md text-rose-400"
                      title={t.app.delete}
                    >
                      <Trash2 className="w-3 h-3" />
                    </button>
                  }
                >
                  <ObsidianSlider
                    label={t.props.opacity}
                    valueLabel={`${Math.round(selectedImgObj.opacity * 100)}%`}
                    min={0.1}
                    max={1}
                    step={0.05}
                    value={selectedImgObj.opacity}
                    onPointerDown={() => pushUndoCheckpoint()}
                    onChange={(v) => updateImageItem(selectedImgObj.id, { opacity: v }, false)}
                  />
                  <ObsidianSlider
                    label={t.organizer.rotationAngle}
                    valueLabel={`${selectedImgObj.rotation}°`}
                    min={0}
                    max={355}
                    step={5}
                    value={selectedImgObj.rotation}
                    onPointerDown={() => pushUndoCheckpoint()}
                    onChange={(v) => updateImageItem(selectedImgObj.id, { rotation: v }, false)}
                  />
                  <div className="grid grid-cols-2 gap-2.5 pt-1">
                    {(['top', 'bottom', 'left', 'right'] as const).map((edge) => {
                      const val = selectedImgObj.crop?.[edge] ?? 0;
                      const edgeLabel =
                        lang === 'vi'
                          ? { top: 'Cắt trên', bottom: 'Cắt dưới', left: 'Cắt trái', right: 'Cắt phải' }[edge]
                          : `Crop ${edge[0].toUpperCase()}`;
                      return (
                        <ObsidianSlider
                          key={edge}
                          label={edgeLabel}
                          valueLabel={`${Math.round(val * 100)}%`}
                          min={0}
                          max={0.4}
                          step={0.02}
                          value={val}
                          onPointerDown={() => pushUndoCheckpoint()}
                          onChange={(v) =>
                            updateImageItem(
                              selectedImgObj.id,
                              {
                                crop: {
                                  top: selectedImgObj.crop?.top ?? 0,
                                  right: selectedImgObj.crop?.right ?? 0,
                                  bottom: selectedImgObj.crop?.bottom ?? 0,
                                  left: selectedImgObj.crop?.left ?? 0,
                                  [edge]: v,
                                },
                              },
                              false
                            )
                          }
                        />
                      );
                    })}
                  </div>
                </InspectorSection>
              )}

              {/* 3. Selected Signature Inspector */}
              {selectedSigObj && (
                <InspectorSection
                  title={lang === 'vi' ? 'Chữ ký đang chọn' : 'Selected Signature'}
                  defaultOpen
                  rightSlot={
                    <button
                      onClick={() => deletePlacedSignature(selectedSigObj.id)}
                      className="glass-ghost-btn w-6 h-6 rounded-md text-rose-400"
                      title={t.app.delete}
                    >
                      <Trash2 className="w-3 h-3" />
                    </button>
                  }
                >
                  <input
                    value={selectedSigObj.signerName}
                    onFocus={() => pushUndoCheckpoint()}
                    onChange={(e) =>
                      updatePlacedSignature(
                        selectedSigObj.id,
                        { signerName: e.target.value },
                        false
                      )
                    }
                    placeholder={t.signature.signerName}
                    className="obsidian-input w-full rounded-xl px-2.5 py-1.5 text-xs"
                  />
                  <ObsidianSwitch
                    label={t.signature.showTimestamp}
                    checked={selectedSigObj.showMetadataBadge}
                    onChange={(checked) =>
                      updatePlacedSignature(selectedSigObj.id, { showMetadataBadge: checked })
                    }
                  />
                </InspectorSection>
              )}

              {/* 4. Selected Custom Form Field Inspector */}
              {selectedFormObj && (
                <InspectorSection
                  title={lang === 'vi' ? 'Ô biểu mẫu đang chọn' : 'Selected Form Field'}
                  defaultOpen
                  rightSlot={
                    <button
                      onClick={() => deleteFormField(selectedFormObj.id)}
                      className="glass-ghost-btn w-6 h-6 rounded-md text-rose-400"
                      title={t.app.delete}
                    >
                      <Trash2 className="w-3 h-3" />
                    </button>
                  }
                >
                  <div>
                    <label className="text-[10px] text-[#94A3B8] block mb-1">
                      {lang === 'vi' ? 'Tên trường (Field Name)' : 'Field Name'}
                    </label>
                    <input
                      value={selectedFormObj.name}
                      onFocus={() => pushUndoCheckpoint()}
                      onChange={(e) =>
                        updateFormField(selectedFormObj.id, { name: e.target.value }, false)
                      }
                      className="obsidian-input w-full rounded-xl px-2.5 py-1.5 text-xs font-mono"
                    />
                  </div>
                  <ObsidianSwitch
                    label={lang === 'vi' ? 'Bắt buộc (Required)' : 'Required'}
                    checked={Boolean(selectedFormObj.required)}
                    onChange={(checked) =>
                      updateFormField(selectedFormObj.id, { required: checked })
                    }
                  />
                  {selectedFormObj.type === 'text' && (
                    <ObsidianSwitch
                      label={lang === 'vi' ? 'Nhiều dòng (Multiline)' : 'Multiline'}
                      checked={Boolean(selectedFormObj.multiline)}
                      onChange={(checked) =>
                        updateFormField(selectedFormObj.id, { multiline: checked })
                      }
                    />
                  )}
                  {selectedFormObj.type === 'dropdown' && (
                    <div>
                      <label className="text-[10px] text-[#94A3B8] block mb-1">
                        {lang === 'vi'
                          ? 'Danh sách tùy chọn (mỗi dòng 1 mục)'
                          : 'Dropdown options (1 per line)'}
                      </label>
                      <textarea
                        rows={3}
                        value={(selectedFormObj.options || []).join('\n')}
                        onFocus={() => pushUndoCheckpoint()}
                        onChange={(e) =>
                          updateFormField(
                            selectedFormObj.id,
                            {
                              options: e.target.value
                                .split('\n')
                                .map((s) => s.trim())
                                .filter(Boolean),
                            },
                            false
                          )
                        }
                        className="obsidian-input w-full rounded-xl p-2 text-xs"
                      />
                    </div>
                  )}
                </InspectorSection>
              )}

              {/* 5. Form Data Actions (Forms Mode Only) */}
              {isFormContext && (
                <InspectorSection
                  title={lang === 'vi' ? 'Dữ liệu Biểu mẫu' : 'Form Data (JSON)'}
                  defaultOpen
                >
                  <div className="grid grid-cols-2 gap-1.5">
                    <button
                      onClick={handleExportFormJson}
                      className="glass-pill-btn py-1.5 rounded-xl text-[11px]"
                    >
                      <Download className="w-3 h-3 text-[var(--accent-primary)]" />
                      <span>{t.app.export}</span>
                    </button>
                    <button
                      onClick={handleImportFormJson}
                      className="glass-pill-btn py-1.5 rounded-xl text-[11px]"
                    >
                      <Upload className="w-3 h-3 text-[var(--accent-secondary)]" />
                      <span>{t.app.import}</span>
                    </button>
                  </div>
                  <button
                    onClick={() => {
                      resetFormValues();
                      pushToast(lang === 'vi' ? 'Đã đặt lại biểu mẫu' : 'Form reset', 'cyan');
                    }}
                    className="glass-pill-btn w-full py-1.5 rounded-xl text-[11px] text-amber-300"
                  >
                    <RotateCcw className="w-3 h-3" />
                    <span>{lang === 'vi' ? 'Xóa sạch giá trị đã điền' : 'Reset Form Values'}</span>
                  </button>
                </InspectorSection>
              )}

              {/* 6. Stroke, Fill & Opacity (Drawing / Markup / Measure / Selected Annotation Only) */}
              {(isDrawingContext || isMeasureContext || isStampContext) && (
                <InspectorSection
                  title={
                    selectedAnnObj
                      ? `${t.props.strokeColor} (${selectedAnnObj.kind})`
                      : lang === 'vi'
                      ? 'Màu sắc & Nét vẽ'
                      : 'Stroke & Appearance'
                  }
                  defaultOpen
                  rightSlot={
                    selectedAnnObj ? (
                      <button
                        onClick={() => deleteAnnotation(selectedAnnObj.id)}
                        className="glass-ghost-btn w-6 h-6 rounded-md text-rose-400"
                        title={t.app.delete}
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    ) : undefined
                  }
                >
                  <div className="flex flex-wrap gap-2 items-center">
                    {SWATCHES.map((hex) => (
                      <button
                        key={hex}
                        onClick={() => applyStylePatch({ strokeColor: hex })}
                        className={`w-5 h-5 rounded-full transition border ${
                          activeStrokeColor === hex
                            ? 'scale-115 ring-2 ring-[var(--accent-primary)] border-white'
                            : 'border-white/25 hover:scale-105'
                        }`}
                        style={{ backgroundColor: hex }}
                      />
                    ))}
                    <input
                      type="color"
                      value={activeStrokeColor}
                      onFocus={() => pushUndoCheckpoint()}
                      onChange={(e) => applyStylePatch({ strokeColor: e.target.value }, false)}
                      className="w-5 h-5 rounded-full bg-transparent cursor-pointer border-0"
                    />
                  </div>

                  {!isStampContext && (
                    <ObsidianSlider
                      label={t.props.strokeWidth}
                      valueLabel={`${activeStrokeWidth}px`}
                      min={1}
                      max={16}
                      step={0.5}
                      value={activeStrokeWidth}
                      onPointerDown={() => pushUndoCheckpoint()}
                      onChange={(v) => applyStylePatch({ strokeWidth: v }, false)}
                    />
                  )}

                  <ObsidianSlider
                    label={t.props.opacity}
                    valueLabel={`${Math.round(activeOpacity * 100)}%`}
                    min={0.15}
                    max={1}
                    step={0.05}
                    value={activeOpacity}
                    onPointerDown={() => pushUndoCheckpoint()}
                    onChange={(v) => applyStylePatch({ opacity: v }, false)}
                  />

                  {!isStampContext && (
                    <ObsidianSwitch
                      label={t.props.dashed}
                      checked={activeDashed}
                      onChange={(checked) => applyStylePatch({ dashed: checked })}
                    />
                  )}
                </InspectorSection>
              )}

              {/* 7. Typography & Text Box Studio (Text Tools / Selected Text Only) */}
              {isTextContext && (
                <>
                  <InspectorSection
                    title={
                      selectedTextObj
                        ? selectedTextObj.isReplacement
                          ? lang === 'vi'
                            ? 'Sửa chữ gốc'
                            : 'Editing Existing Text'
                          : lang === 'vi'
                          ? 'Hộp văn bản'
                          : 'Editing Text Box'
                        : lang === 'vi'
                        ? 'Kiểu chữ & Định dạng'
                        : 'Typography'
                    }
                    defaultOpen
                    rightSlot={
                      selectedTextObj ? (
                        <div className="flex items-center gap-0.5">
                          <button
                            onClick={() =>
                              addTextEdit({
                                ...selectedTextObj,
                                id: crypto.randomUUID(),
                                isReplacement: false,
                                rect: {
                                  ...selectedTextObj.rect,
                                  x: Math.min(0.72, selectedTextObj.rect.x + 0.03),
                                  y: Math.min(0.88, selectedTextObj.rect.y + 0.03),
                                },
                              })
                            }
                            title={lang === 'vi' ? 'Nhân bản' : 'Duplicate'}
                            className="glass-ghost-btn w-6 h-6 rounded-md text-[var(--accent-primary)]"
                          >
                            <CopyPlus className="w-3 h-3" />
                          </button>
                          {selectedTextObj.isReplacement &&
                            selectedTextObj.originalText !== undefined && (
                              <button
                                onClick={() =>
                                  updateTextEdit(selectedTextObj.id, {
                                    text: selectedTextObj.originalText,
                                  })
                                }
                                title={lang === 'vi' ? 'Khôi phục chữ gốc' : 'Restore original'}
                                className="glass-ghost-btn w-6 h-6 rounded-md text-amber-300"
                              >
                                <RotateCcw className="w-3 h-3" />
                              </button>
                            )}
                          <button
                            onClick={() => deleteTextEdit(selectedTextObj.id)}
                            title={t.app.delete}
                            className="glass-ghost-btn w-6 h-6 rounded-md text-rose-400"
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        </div>
                      ) : undefined
                    }
                  >
                    {/* Font Picker (Built-in + PC System + Imported .TTF/.OTF) */}
                    <FontPicker
                      variant="panel"
                      value={selectedTextObj?.fontFamily ?? toolStyle.fontFamily}
                      onChange={(ff) => applyStylePatch({ fontFamily: ff })}
                    />

                    {/* Font Size Stepper + Presets */}
                    <div className="flex items-center gap-1.5">
                      <button
                        onClick={() =>
                          applyStylePatch({
                            fontSize: Math.max(
                              6,
                              (selectedTextObj?.fontSize ?? toolStyle.fontSize) - 1
                            ),
                          })
                        }
                        className="glass-pill-btn w-7 h-7 rounded-lg text-[11px] font-bold"
                      >
                        A-
                      </button>
                      <input
                        type="number"
                        min={6}
                        max={144}
                        value={Math.round(selectedTextObj?.fontSize ?? toolStyle.fontSize)}
                        onChange={(e) =>
                          applyStylePatch({
                            fontSize: Math.max(6, Math.min(144, Number(e.target.value) || 12)),
                          })
                        }
                        className="obsidian-input w-14 h-7 rounded-lg px-2 text-center text-xs font-mono tabular-nums"
                      />
                      <button
                        onClick={() =>
                          applyStylePatch({
                            fontSize: Math.min(
                              144,
                              (selectedTextObj?.fontSize ?? toolStyle.fontSize) + 1
                            ),
                          })
                        }
                        className="glass-pill-btn w-7 h-7 rounded-lg text-[11px] font-bold"
                      >
                        A+
                      </button>
                      <select
                        value=""
                        onChange={(e) => {
                          if (e.target.value) applyStylePatch({ fontSize: Number(e.target.value) });
                        }}
                        className="obsidian-select flex-1 h-7 rounded-lg px-1.5 text-[11px] font-mono text-[#94A3B8]"
                      >
                        <option value="" className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]">
                          {lang === 'vi' ? 'Cỡ...' : 'Size...'}
                        </option>
                        {[8, 10, 11, 12, 14, 16, 18, 22, 28, 36, 48, 72].map((sz) => (
                          <option
                            key={sz}
                            value={sz}
                            className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]"
                          >
                            {sz} pt
                          </option>
                        ))}
                      </select>
                    </div>

                    {/* B / I / U / S Segmented */}
                    <div className="glass-segmented rounded-xl w-full grid grid-cols-4">
                      <button
                        data-active={selectedTextObj?.bold ?? toolStyle.bold}
                        onClick={() =>
                          applyStylePatch({ bold: !(selectedTextObj?.bold ?? toolStyle.bold) })
                        }
                        className="glass-ghost-btn h-7 rounded-lg text-xs font-bold"
                      >
                        B
                      </button>
                      <button
                        data-active={selectedTextObj?.italic ?? toolStyle.italic}
                        onClick={() =>
                          applyStylePatch({ italic: !(selectedTextObj?.italic ?? toolStyle.italic) })
                        }
                        className="glass-ghost-btn h-7 rounded-lg text-xs italic"
                      >
                        I
                      </button>
                      <button
                        data-active={selectedTextObj?.underline ?? toolStyle.underline}
                        onClick={() =>
                          applyStylePatch({
                            underline: !(selectedTextObj?.underline ?? toolStyle.underline),
                          })
                        }
                        className="glass-ghost-btn h-7 rounded-lg text-xs underline"
                      >
                        U
                      </button>
                      <button
                        data-active={selectedTextObj?.strikethrough ?? toolStyle.strikethrough}
                        onClick={() =>
                          applyStylePatch({
                            strikethrough: !(
                              selectedTextObj?.strikethrough ?? toolStyle.strikethrough
                            ),
                          })
                        }
                        className="glass-ghost-btn h-7 rounded-lg text-xs line-through"
                      >
                        S
                      </button>
                    </div>

                    {/* Alignment + Case Transform */}
                    <div className="grid grid-cols-2 gap-1.5">
                      <div className="glass-segmented rounded-xl grid grid-cols-3">
                        {(
                          [
                            ['left', <AlignLeft key="l" className="w-3.5 h-3.5" />],
                            ['center', <AlignCenter key="c" className="w-3.5 h-3.5" />],
                            ['right', <AlignRight key="r" className="w-3.5 h-3.5" />],
                          ] as const
                        ).map(([al, icon]) => (
                          <button
                            key={al}
                            data-active={(selectedTextObj?.align ?? toolStyle.align) === al}
                            onClick={() => applyStylePatch({ align: al })}
                            className="glass-ghost-btn h-7 rounded-lg"
                          >
                            {icon}
                          </button>
                        ))}
                      </div>

                      <div className="glass-segmented rounded-xl grid grid-cols-4">
                        {(
                          [
                            ['none', 'Aa'],
                            ['uppercase', 'AA'],
                            ['lowercase', 'aa'],
                            ['capitalize', 'Ab'],
                          ] as const
                        ).map(([tr, lbl]) => (
                          <button
                            key={tr}
                            data-active={
                              (selectedTextObj?.textTransform ?? toolStyle.textTransform) === tr
                            }
                            onClick={() => applyStylePatch({ textTransform: tr })}
                            className="glass-ghost-btn h-7 rounded-lg text-[10px] font-mono"
                          >
                            {lbl}
                          </button>
                        ))}
                      </div>
                    </div>

                    {/* Text Color */}
                    <div>
                      <label className="text-[10px] uppercase tracking-wider text-[#94A3B8] block mb-1.5">
                        {lang === 'vi' ? 'Màu chữ' : 'Text Color'}
                      </label>
                      <div className="flex flex-wrap items-center gap-1.5">
                        {[
                          '#0F172A',
                          '#1E3A8A',
                          '#0284C7',
                          '#059669',
                          '#DC2626',
                          '#D97706',
                          '#E2E8F0',
                        ].map((hex) => (
                          <button
                            key={hex}
                            onClick={() => applyStylePatch({ textColor: hex })}
                            className={`w-5 h-5 rounded-full border transition ${
                              (selectedTextObj?.color ?? toolStyle.textColor) === hex
                                ? 'ring-2 ring-[var(--accent-primary)] border-white scale-110'
                                : 'border-white/25 hover:scale-105'
                            }`}
                            style={{ backgroundColor: hex }}
                          />
                        ))}
                        <input
                          type="color"
                          value={selectedTextObj?.color ?? toolStyle.textColor}
                          onFocus={() => pushUndoCheckpoint()}
                          onChange={(e) => applyStylePatch({ textColor: e.target.value }, false)}
                          className="w-5 h-5 rounded-full bg-transparent cursor-pointer border-0"
                        />
                      </div>
                    </div>
                  </InspectorSection>

                  {/* Collapsible Advanced Box Styling */}
                  <InspectorSection
                    title={lang === 'vi' ? 'Khung hộp & Giãn cách' : 'Box & Spacing'}
                    defaultOpen={Boolean(selectedTextObj)}
                  >
                    <div>
                      <div className="flex items-center justify-between mb-1.5">
                        <label className="text-[10px] uppercase tracking-wider text-[#94A3B8]">
                          {lang === 'vi' ? 'Màu nền hộp chữ' : 'Box Background'}
                        </label>
                        <button
                          data-active={
                            (selectedTextObj?.backgroundColor ?? toolStyle.textBackgroundColor) ===
                            'transparent'
                          }
                          onClick={() => applyStylePatch({ textBackgroundColor: 'transparent' })}
                          className="glass-ghost-btn px-2 py-0.5 rounded-md text-[10px]"
                        >
                          {lang === 'vi' ? 'Trong suốt' : 'None'}
                        </button>
                      </div>
                      <div className="flex flex-wrap items-center gap-1.5">
                        {['#FFFFFF', '#F8FAFC', '#FEF9C3', '#FAF6EF', '#141210'].map((hex) => (
                          <button
                            key={hex}
                            onClick={() => applyStylePatch({ textBackgroundColor: hex })}
                            className={`w-5 h-5 rounded-md border ${
                              (selectedTextObj?.backgroundColor ??
                                toolStyle.textBackgroundColor) === hex
                                ? 'ring-2 ring-[var(--accent-primary)] border-white'
                                : 'border-[var(--border-strong)]'
                            }`}
                            style={{ backgroundColor: hex }}
                          />
                        ))}
                        <input
                          type="color"
                          value={
                            (selectedTextObj?.backgroundColor ?? toolStyle.textBackgroundColor) ===
                            'transparent'
                              ? '#FFFFFF'
                              : selectedTextObj?.backgroundColor ?? toolStyle.textBackgroundColor
                          }
                          onFocus={() => pushUndoCheckpoint()}
                          onChange={(e) =>
                            applyStylePatch({ textBackgroundColor: e.target.value }, false)
                          }
                          className="w-5 h-5 rounded bg-transparent cursor-pointer border-0"
                        />
                      </div>
                    </div>

                    <ObsidianSlider
                      label={lang === 'vi' ? 'Giãn dòng' : 'Line Height'}
                      valueLabel={`${(selectedTextObj?.lineHeight ?? toolStyle.lineHeight).toFixed(2)}×`}
                      min={1}
                      max={2.4}
                      step={0.05}
                      value={selectedTextObj?.lineHeight ?? toolStyle.lineHeight}
                      onPointerDown={() => pushUndoCheckpoint()}
                      onChange={(v) => applyStylePatch({ lineHeight: v }, false)}
                    />
                    <ObsidianSlider
                      label={lang === 'vi' ? 'Giãn chữ' : 'Letter Spacing'}
                      valueLabel={`${selectedTextObj?.letterSpacing ?? toolStyle.letterSpacing}pt`}
                      min={-1}
                      max={8}
                      step={0.5}
                      value={selectedTextObj?.letterSpacing ?? toolStyle.letterSpacing}
                      onPointerDown={() => pushUndoCheckpoint()}
                      onChange={(v) => applyStylePatch({ letterSpacing: v }, false)}
                    />
                    <div className="grid grid-cols-2 gap-2.5">
                      <ObsidianSlider
                        label={lang === 'vi' ? 'Viền' : 'Border'}
                        valueLabel={`${selectedTextObj?.borderWidth ?? toolStyle.textBorderWidth}px`}
                        min={0}
                        max={6}
                        step={1}
                        value={selectedTextObj?.borderWidth ?? toolStyle.textBorderWidth}
                        onPointerDown={() => pushUndoCheckpoint()}
                        onChange={(v) => applyStylePatch({ textBorderWidth: v }, false)}
                      />
                      <ObsidianSlider
                        label={lang === 'vi' ? 'Đệm' : 'Padding'}
                        valueLabel={`${selectedTextObj?.padding ?? toolStyle.textPadding}px`}
                        min={0}
                        max={16}
                        step={1}
                        value={selectedTextObj?.padding ?? toolStyle.textPadding}
                        onPointerDown={() => pushUndoCheckpoint()}
                        onChange={(v) => applyStylePatch({ textPadding: v }, false)}
                      />
                    </div>
                    <ObsidianSlider
                      label={lang === 'vi' ? 'Xoay góc hộp chữ' : 'Text Rotation'}
                      valueLabel={`${selectedTextObj?.rotation ?? toolStyle.textRotation}°`}
                      min={-180}
                      max={180}
                      step={5}
                      value={selectedTextObj?.rotation ?? toolStyle.textRotation}
                      onPointerDown={() => pushUndoCheckpoint()}
                      onChange={(v) => applyStylePatch({ textRotation: v }, false)}
                    />
                  </InspectorSection>
                </>
              )}

              {/* 8. Stamp Presets + Custom Image Stamp */}
              {isStampContext && (
                <InspectorSection title={t.props.stampSelect} defaultOpen>
                  <div className="flex flex-col gap-1.5">
                    {STAMP_PRESETS.map((sp) => (
                      <button
                        key={sp.id}
                        onClick={() =>
                          updateToolStyle({
                            stampPreset: sp.id,
                            customStampText: sp.label,
                            strokeColor: sp.color,
                            stampImageDataUrl: undefined,
                          })
                        }
                        className={`px-3 py-1.5 rounded-xl text-xs font-bold tracking-wide text-left border ${
                          toolStyle.stampPreset === sp.id && !toolStyle.stampImageDataUrl
                            ? 'bg-[var(--accent-primary-bg)] border-[var(--border-accent)]'
                            : 'bg-[var(--surface-subtle)] border-[var(--border-hairline)] hover:border-[var(--border-strong)]'
                        }`}
                        style={{ color: sp.color }}
                      >
                        {sp.label}
                      </button>
                    ))}
                  </div>
                  <input
                    value={toolStyle.customStampText}
                    onChange={(e) =>
                      updateToolStyle({
                        customStampText: e.target.value,
                        stampImageDataUrl: undefined,
                      })
                    }
                    placeholder={t.props.customStamp}
                    className="obsidian-input w-full rounded-xl px-2.5 py-1.5 text-xs"
                  />
                  <label className="glass-pill-btn w-full py-2 rounded-xl text-xs cursor-pointer">
                    <ImagePlus className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                    <span>
                      {toolStyle.stampImageDataUrl
                        ? lang === 'vi'
                          ? 'Đã chọn ảnh con dấu'
                          : 'Image Stamp Loaded'
                        : lang === 'vi'
                        ? 'Tải ảnh con dấu / Logo...'
                        : 'Upload Image Stamp...'}
                    </span>
                    <input
                      type="file"
                      accept="image/png,image/jpeg,image/webp"
                      className="hidden"
                      onChange={handleUploadStampImage}
                    />
                  </label>
                </InspectorSection>
              )}

              {/* 9. Measurement Calibration */}
              {isMeasureContext && (
                <InspectorSection
                  title={`${t.props.measureUnit} & ${t.props.measureScale}`}
                  defaultOpen
                >
                  <div className="glass-segmented rounded-xl w-full grid grid-cols-5">
                    {(['mm', 'cm', 'm', 'in', 'pt'] as MeasureUnit[]).map((u) => (
                      <button
                        key={u}
                        data-active={toolStyle.measureUnit === u}
                        onClick={() => updateToolStyle({ measureUnit: u })}
                        className="glass-ghost-btn h-7 rounded-lg text-[11px] font-mono"
                      >
                        {u}
                      </button>
                    ))}
                  </div>
                  <div className="flex items-center justify-between text-xs gap-2">
                    <span className="text-[#94A3B8]">
                      {lang === 'vi' ? 'Tỷ lệ bản vẽ ×' : 'Drawing Scale ×'}
                    </span>
                    <input
                      type="number"
                      step={1}
                      min={0.01}
                      value={toolStyle.measureScaleFactor}
                      onChange={(e) =>
                        updateToolStyle({
                          measureScaleFactor: Math.max(0.01, Number(e.target.value) || 1),
                        })
                      }
                      className="obsidian-input w-24 rounded-xl px-2.5 py-1 text-xs font-mono tabular-nums text-[var(--accent-primary)]"
                    />
                  </div>
                </InspectorSection>
              )}

              {/* 10. Author Profile & Flatten Option (Collapsible Accordion) */}
              <InspectorSection
                title={lang === 'vi' ? 'Tác giả & Xuất tệp' : 'Author & Save'}
                defaultOpen={false}
              >
                <div>
                  <label className="text-[10px] uppercase tracking-wider text-[#94A3B8] flex items-center gap-1 mb-1">
                    <User className="w-3 h-3 text-[var(--accent-primary)]" />
                    <span>{lang === 'vi' ? 'Tên tác giả chú thích' : 'Annotation Author'}</span>
                  </label>
                  <input
                    value={authorName}
                    onChange={(e) => setAuthorName(e.target.value)}
                    className="obsidian-input w-full rounded-xl px-2.5 py-1.5 text-xs"
                  />
                </div>
                <ObsidianSwitch
                  label={lang === 'vi' ? 'Làm phẳng chú thích khi lưu' : 'Flatten annotations on save'}
                  checked={toolStyle.flattenAnnotations}
                  onChange={(checked) => updateToolStyle({ flattenAnnotations: checked })}
                />
                <ObsidianSwitch
                  label={lang === 'vi' ? 'Làm phẳng biểu mẫu khi lưu' : 'Flatten form fields on save'}
                  checked={toolStyle.flattenForms}
                  onChange={(checked) =>
                    updateToolStyle({ flattenForms: checked, flattenOnSave: checked })
                  }
                />
              </InspectorSection>
            </>
          )}

          {/* ================= SECURITY, SIGNATURES & REDACTION ================= */}
          {rightDockTab === 'security' && (
            <>
              <InspectorSection
                title={lang === 'vi' ? 'Chữ ký số (PKCS#7/PAdES)' : 'Digital Signatures'}
                badge={digitalSigs.length}
                defaultOpen
              >
                {digitalSigs.length === 0 ? (
                  <p className="text-[11px] text-[#64748B]">
                    {lang === 'vi'
                      ? 'Tài liệu chưa có chữ ký số mật mã.'
                      : 'No cryptographic signatures embedded.'}
                  </p>
                ) : (
                  <div className="space-y-1.5">
                    {digitalSigs.map((sig) => {
                      const status =
                        sig.verificationStatus ??
                        (sig.signatureIntact
                          ? sig.coversWholeDocument
                            ? sig.certificateExpired
                              ? 'expired'
                              : sig.certificateSelfSigned
                              ? 'selfSignedValid'
                              : 'unverifiedIssuer'
                            : 'modifiedAfterSigning'
                          : 'invalid');
                      const isTrusted = status === 'trustedValid';
                      const isWarn =
                        status === 'selfSignedValid' ||
                        status === 'unverifiedIssuer' ||
                        status === 'expired' ||
                        status === 'modifiedAfterSigning' ||
                        status === 'legacyUnverified';
                      const statusText =
                        status === 'trustedValid'
                          ? lang === 'vi'
                            ? 'Hợp lệ & Tin cậy (Windows Root)'
                            : 'Trusted & Valid (OS Root)'
                          : status === 'selfSignedValid'
                          ? lang === 'vi'
                            ? 'Nguyên vẹn (Tự ký)'
                            : 'Intact (Self-Signed)'
                          : status === 'unverifiedIssuer'
                          ? lang === 'vi'
                            ? 'Nguyên vẹn (CA chưa tin cậy)'
                            : 'Intact (Unverified CA)'
                          : status === 'expired'
                          ? lang === 'vi'
                            ? 'Chứng thư đã hết hạn'
                            : 'Certificate expired'
                          : status === 'modifiedAfterSigning'
                          ? lang === 'vi'
                            ? 'Có cập nhật sau khi ký'
                            : 'Updated after signing'
                          : status === 'legacyUnverified'
                          ? lang === 'vi'
                            ? 'Chưa xác thực'
                            : 'Legacy unverified'
                          : lang === 'vi'
                          ? 'Chữ ký không hợp lệ / Bị giả mạo'
                          : 'Invalid / Tampered signature';
                      return (
                        <div
                          key={sig.id}
                          title={sig.verificationDetail || sig.error}
                          className={`rounded-xl p-2.5 border text-[11px] ${
                            isTrusted
                              ? 'bg-emerald-500/10 border-emerald-400/35 text-emerald-200'
                              : isWarn
                              ? 'bg-amber-500/10 border-amber-400/35 text-amber-300'
                              : 'bg-rose-500/10 border-rose-400/35 text-rose-200'
                          }`}
                        >
                          <div className="font-semibold truncate flex items-center gap-1.5">
                            {isTrusted ? (
                              <ShieldCheck className="w-3.5 h-3.5 shrink-0" />
                            ) : isWarn ? (
                              <ShieldAlert className="w-3.5 h-3.5 shrink-0" />
                            ) : (
                              <ShieldX className="w-3.5 h-3.5 shrink-0" />
                            )}
                            <span className="truncate">{sig.signerName}</span>
                          </div>
                          <div className="text-[10px] opacity-85 mt-0.5">
                            {sig.isPades ? 'PAdES-B-B' : 'PKCS#7'}
                            {sig.algorithm ? ` (${sig.algorithm})` : ''} • {statusText}
                            {status !== 'invalid' && sig.chainVerified !== undefined
                              ? sig.chainVerified
                                ? ' • X.509 OK'
                                : lang === 'vi'
                                ? ' • Chuỗi CA thiếu'
                                : ' • Missing CA chain'
                              : ''}
                          </div>
                        </div>
                      );
                    })}
                  </div>
                )}
                <button
                  onClick={() => setActiveModal('signature')}
                  className="glass-pill-btn w-full py-1.5 rounded-xl text-[11px] text-[var(--accent-primary)]"
                >
                  {lang === 'vi' ? 'Ký số chứng thư .P12 / PAdES...' : 'Sign with .P12 / PAdES...'}
                </button>
              </InspectorSection>

              <InspectorSection title={t.security.regexRedactTitle} defaultOpen>
                <div className="grid grid-cols-2 gap-1.5">
                  {REGEX_PATTERNS.map((rp) => (
                    <button
                      key={rp.id}
                      onClick={() => handleRegexAutoScan(rp.pattern)}
                      className="glass-pill-btn py-1.5 px-2 rounded-xl text-[11px]"
                    >
                      {regexLabels[rp.id]}
                    </button>
                  ))}
                </div>
                <div>
                  <label className="text-[10px] uppercase tracking-wider text-[#94A3B8] block mb-1">
                    {lang === 'vi' ? 'Nhãn che phủ' : 'Overlay Label'}
                  </label>
                  <input
                    value={toolStyle.redactionOverlayText}
                    onChange={(e) => updateToolStyle({ redactionOverlayText: e.target.value })}
                    className="obsidian-input w-full rounded-xl px-2.5 py-1.5 text-xs font-mono"
                  />
                </div>
                <ObsidianSwitch
                  label={
                    lang === 'vi'
                      ? 'Đốt cứng Raster 250 DPI'
                      : '250 DPI Raster-Burn'
                  }
                  description={
                    lang === 'vi'
                      ? 'Xóa sạch dữ liệu ảnh scan bên dưới'
                      : 'Purges underlying scanned pixels'
                  }
                  checked={rasterBurnRedaction}
                  onChange={setRasterBurnRedaction}
                />
              </InspectorSection>

              <div className="space-y-1.5">
                <div className="text-[11px] font-semibold text-[#94A3B8] px-1">
                  {lang === 'vi' ? 'Vùng chờ che xóa' : 'Pending Redactions'} (
                  {activeTab.edits.redactions.length})
                </div>
                {activeTab.edits.redactions.map((mark) => (
                  <div
                    key={mark.id}
                    onClick={() => onJumpToPage(mark.pageNumber)}
                    className="rounded-xl bg-white/[0.025] border border-white/[0.06] hover:border-white/[0.14] px-2.5 py-2 flex items-center justify-between gap-2 text-xs cursor-pointer transition"
                  >
                    <div className="min-w-0">
                      <span className="text-[10px] font-mono tabular-nums text-rose-400 mr-1.5">
                        p.{mark.pageNumber}
                      </span>
                      <span className="text-[#F1F5F9] truncate">
                        {mark.matchedText || mark.overlayText}
                      </span>
                    </div>
                    <button
                      onClick={(e) => {
                        e.stopPropagation();
                        deleteRedactionMark(mark.id);
                      }}
                      className="text-rose-400 hover:bg-rose-500/20 p-1 rounded"
                    >
                      <Trash2 className="w-3 h-3" />
                    </button>
                  </div>
                ))}
              </div>

              {activeTab.edits.redactions.length > 0 && (
                <div className="space-y-2 pt-2 border-t border-white/[0.06]">
                  <p className="text-[11px] text-rose-300/90 leading-relaxed">
                    {t.props.redactWarning}
                  </p>
                  <button
                    disabled={redacting}
                    onClick={handleApplyPermanentRedactions}
                    className="w-full py-2.5 px-3 rounded-xl text-xs font-semibold bg-gradient-to-r from-rose-500 to-rose-600 text-white shadow-[0_8px_24px_-6px_rgba(244,63,94,0.55)] hover:brightness-110 transition"
                  >
                    {redacting ? '...' : t.props.saveRedactedCopy}
                  </button>
                </div>
              )}

              <button
                onClick={() => setActiveModal('security')}
                className="glass-pill-btn w-full py-2 rounded-xl text-xs font-medium mt-auto"
              >
                <Lock className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                <span>{t.security.title}</span>
              </button>
            </>
          )}

          {/* ================= OCR SIDEBAR ================= */}
          {rightDockTab === 'ocr' && (
            <div className="space-y-3">
              <div className="rounded-2xl bg-white/[0.025] border border-white/[0.06] p-3.5 text-xs text-[#94A3B8] leading-relaxed">
                {t.ocr.resultPlaceholder}
              </div>
              <div className="rounded-2xl bg-white/[0.025] border border-white/[0.06] px-3.5 py-2.5 flex items-center justify-between text-xs">
                <span className="text-[#94A3B8]">
                  {lang === 'vi' ? 'Trang đã nhúng OCR' : 'Searchable OCR Pages'}
                </span>
                <span className="font-mono tabular-nums font-semibold text-[var(--accent-primary)]">
                  {Object.keys(activeTab.edits.ocrLayers).length}
                </span>
              </div>
              <button
                onClick={() => setActiveModal('ocr')}
                className="glass-cta-btn w-full py-2.5 rounded-xl text-xs"
              >
                <ScanText className="w-4 h-4" />
                <span>{t.ocr.title}</span>
              </button>
            </div>
          )}
        </div>
      </div>
    </aside>
  );
};
