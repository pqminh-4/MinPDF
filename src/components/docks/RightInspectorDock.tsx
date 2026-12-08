import React, { useMemo, useState } from 'react';
import {
  AlignCenter,
  AlignLeft,
  AlignRight,
  ChevronDown,
  ChevronLeft,
  ChevronRight,
  ChevronUp,
  CopyPlus,
  Download,
  ImagePlus,
  Lock,
  RotateCcw,
  ScanText,
  Search,
  ShieldAlert,
  ShieldCheck,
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
import { verifyPdfDigitalSignatures } from '@/services/pdf/digitalSignatureService';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import { FontPicker } from '@/components/common/FontPicker';
import type { MeasureUnit, RedactionMark, RightDockTab } from '@/types/pdf';

interface RightInspectorDockProps {
  onJumpToPage: (page: number) => void;
}

const SWATCHES = [
  '#22D3EE',
  '#3B82F6',
  '#F59E0B',
  '#10B981',
  '#F43F5E',
  '#A855F7',
  '#0F172A',
  '#E2E8F0',
];

const STAMP_PRESETS = [
  { id: 'APPROVED', label: 'ĐÃ DUYỆT / APPROVED', color: '#10B981' },
  { id: 'CONFIDENTIAL', label: 'MẬT / CONFIDENTIAL', color: '#F43F5E' },
  { id: 'DRAFT', label: 'BẢN NHÁP / DRAFT', color: '#F59E0B' },
  { id: 'URGENT', label: 'KHẨN / URGENT', color: '#EF4444' },
  { id: 'VERIFIED', label: 'ĐÃ XÁC THỰC', color: '#22D3EE' },
];

const REGEX_PATTERNS: Array<{ id: string; pattern: string }> = [
  { id: 'email', pattern: '[a-zA-Z0-9._%+-]+@[a-zA-Z0-9.-]+\\.[a-zA-Z]{2,}' },
  { id: 'phone', pattern: '(?:\\+84|0)(?:3|5|7|8|9)\\d{8}' },
  { id: 'cccd', pattern: '\\b\\d{12}\\b' },
  { id: 'card', pattern: '\\b(?:\\d{4}[- ]?){3}\\d{4}\\b' },
];

export const RightInspectorDock: React.FC<RightInspectorDockProps> = ({ onJumpToPage }) => {
  const { t, lang } = useTranslation();
  const activeTab = useActiveTab();

  const rightDockOpen = useWorkspaceStore((s) => s.rightDockOpen);
  const rightDockTab = useWorkspaceStore((s) => s.rightDockTab);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const mode = useWorkspaceStore((s) => s.mode);
  const activeTool = useWorkspaceStore((s) => s.activeTool);
  const toolStyle = useWorkspaceStore((s) => s.toolStyle);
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

  const digitalSigs = useMemo(() => {
    if (!activeTab) return [];
    return verifyPdfDigitalSignatures(activeTab.bytes);
  }, [activeTab?.id, activeTab?.byteVersion, activeTab?.bytes]);

  if (!activeTab) return null;

  const selectedTextObj =
    activeTab.edits.textEdits.find((item) => item.id === selectedTextEditId) || null;
  const selectedAnnObj =
    activeTab.edits.annotations.find((item) => item.id === selectedAnnotationId && !item.isNativeImported) || null;
  const selectedImgObj =
    activeTab.edits.images.find((item) => item.id === selectedImageId) || null;
  const selectedSigObj =
    activeTab.edits.signatures.find((item) => item.id === selectedSignatureId) || null;
  const selectedFormObj =
    activeTab.edits.formFields.find((item) => item.id === selectedFormFieldId) || null;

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
    if (!searchQuery.trim()) {
      setSearchMatches([]);
      setSearchRegexError(null);
      return;
    }
    setSearching(true);
    try {
      const doc = await getOrLoadPdfProxy(activeTab);
      const res = await searchInDocument(doc, activeTab.edits.pages, searchQuery, {
        caseSensitive: searchCaseSensitive,
        wholeWord: searchWholeWord,
        regex: searchRegex,
        ocrLayers: activeTab.edits.ocrLayers,
        textEdits: activeTab.edits.textEdits,
      });
      setSearchRegexError(res.regexError);
      setSearchMatches(res.matches);
      if (res.matches.length > 0) {
        onJumpToPage(res.matches[0].pageNumber);
      }
    } finally {
      setSearching(false);
    }
  };

  const handleMarkSearchMatchesForRedaction = () => {
    const marks: RedactionMark[] = searchMatches.flatMap((m) =>
      m.rects.map((rect) => ({
        id: crypto.randomUUID(),
        pageNumber: m.pageNumber,
        rect,
        overlayText: toolStyle.redactionOverlayText || '[MẬT]',
        fillColor: toolStyle.redactionFillColor || '#05070D',
        textColor: '#E2E8F0',
        matchedText: m.text,
      }))
    );
    addRedactionMarksBatch(marks);
    setRightDock(true, 'security');
    pushToast(`+${marks.length} redaction marks`, 'amber');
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
        fillColor: toolStyle.redactionFillColor || '#05070D',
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
        await openPdfSourceAsTab({
          name: result.fileName || outName,
          filePath: result.filePath,
          fileHandle: result.fileHandle,
          bytes: redactedBytes,
          lastModified: Date.now(),
        });
        pushToast(t.notifications.redactionApplied, 'emerald');
      }
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setRedacting(false);
    }
  };

  const handleExportFormJson = async () => {
    const json = exportFormDataToJson(activeTab);
    await getPlatformBridge().saveBinaryFile(
      `${activeTab.name.replace(/\.pdf$/i, '')}_form_data.json`,
      new TextEncoder().encode(json),
      'application/json'
    );
    pushToast(t.notifications.savedSuccess, 'emerald');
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
        pushToast(lang === 'vi' ? 'Tệp JSON biểu mẫu không hợp lệ' : 'Invalid form JSON file', 'rose');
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

  const dockTabs: Array<{ id: RightDockTab; label: string; icon: React.ReactNode; badge?: number }> = [
    {
      id: 'search',
      label: t.docks.search,
      icon: <Search className="w-4 h-4" />,
      badge: searchMatches.length || undefined,
    },
    {
      id: 'properties',
      label: t.docks.properties,
      icon: <Sliders className="w-4 h-4" />,
    },
    {
      id: 'security',
      label: t.docks.security,
      icon: <ShieldAlert className="w-4 h-4" />,
      badge: activeTab.edits.redactions.length + digitalSigs.length || undefined,
    },
    {
      id: 'ocr',
      label: t.docks.ocr,
      icon: <ScanText className="w-4 h-4" />,
      badge: Object.keys(activeTab.edits.ocrLayers).length || undefined,
    },
  ];

  const regexLabels: Record<string, string> = {
    email: t.security.regexEmail,
    phone: t.security.regexPhone,
    cccd: t.security.regexIdCard,
    card: t.security.regexCard,
  };

  const activeStrokeColor = selectedAnnObj?.color ?? toolStyle.strokeColor;
  const activeStrokeWidth = selectedAnnObj?.strokeWidth ?? toolStyle.strokeWidth;
  const activeOpacity = selectedAnnObj?.opacity ?? selectedTextObj?.opacity ?? toolStyle.opacity;
  const activeDashed = selectedAnnObj?.dashed ?? toolStyle.dashed;

  return (
    <aside
      data-inspector-dock="true"
      className="relative z-30 flex items-start pr-3 py-3 gap-2 shrink-0 h-full pointer-events-none"
    >
      {/* Expanded Right Inspector Glass Card */}
      {rightDockOpen && (
        <div className="glass-island rounded-3xl w-72 h-[calc(100%-1.2rem)] flex flex-col overflow-hidden pointer-events-auto animate-glass-in">
          <div className="px-4 py-3 border-b border-white/10 flex items-center justify-between">
            <h3 className="text-xs font-semibold uppercase tracking-[0.14em] text-[#E2E8F0]">
              {dockTabs.find((d) => d.id === rightDockTab)?.label}
            </h3>
            <button
              onClick={() => setRightDock(false)}
              className="text-[#64748B] hover:text-[#E2E8F0] transition"
            >
              <ChevronRight className="w-4 h-4" />
            </button>
          </div>

          <div className="flex-1 overflow-y-auto p-3.5 flex flex-col gap-3.5">
            {/* SEARCH INSPECTOR */}
            {rightDockTab === 'search' && (
              <>
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    handleRunSearch();
                  }}
                  className="flex flex-col gap-2"
                >
                  <div className="glass-well rounded-2xl px-3 py-2 flex items-center gap-2">
                    <Search className="w-3.5 h-3.5 text-[#22D3EE] shrink-0" />
                    <input
                      value={searchQuery}
                      onChange={(e) => setSearchOptions({ query: e.target.value })}
                      placeholder={t.docks.searchPlaceholder}
                      className="w-full bg-transparent text-xs text-[#E2E8F0] placeholder:text-[#64748B] focus:outline-none"
                    />
                  </div>
                  {searchRegexError && (
                    <div className="rounded-xl bg-rose-500/15 border border-rose-500/40 px-2.5 py-1.5 text-[11px] text-rose-300 font-mono">
                      Regex: {searchRegexError}
                    </div>
                  )}
                  <div className="flex items-center justify-between gap-1">
                    <div className="flex items-center gap-1">
                      <button
                        type="button"
                        data-active={searchCaseSensitive}
                        onClick={() => setSearchOptions({ caseSensitive: !searchCaseSensitive })}
                        className="glass-pill-btn px-2 py-1 rounded-lg text-[10px] font-mono"
                        title={t.docks.caseSensitive}
                      >
                        Aa
                      </button>
                      <button
                        type="button"
                        data-active={searchWholeWord}
                        onClick={() => setSearchOptions({ wholeWord: !searchWholeWord })}
                        className="glass-pill-btn px-2 py-1 rounded-lg text-[10px] font-mono"
                        title={t.docks.wholeWord}
                      >
                        W
                      </button>
                      <button
                        type="button"
                        data-active={searchRegex}
                        onClick={() => setSearchOptions({ regex: !searchRegex })}
                        className="glass-pill-btn px-2 py-1 rounded-lg text-[10px] font-mono"
                        title={t.docks.useRegex}
                      >
                        .*
                      </button>
                    </div>
                    <button
                      type="submit"
                      disabled={searching}
                      className="glass-cta-btn px-3 py-1 rounded-xl text-xs"
                    >
                      {searching ? '...' : t.docks.search}
                    </button>
                  </div>
                </form>

                {searchMatches.length > 0 && (
                  <>
                    <div className="flex items-center justify-between text-xs text-[#94A3B8]">
                      <span>
                        {activeSearchMatchIndex + 1} / {searchMatches.length}{' '}
                        {t.docks.matchesFound}
                      </span>
                      <div className="flex items-center gap-1">
                        <button
                          onClick={() => {
                            const nextIdx =
                              (activeSearchMatchIndex - 1 + searchMatches.length) %
                              searchMatches.length;
                            setActiveSearchMatchIndex(nextIdx);
                            onJumpToPage(searchMatches[nextIdx].pageNumber);
                          }}
                          className="glass-pill-btn w-6 h-6 rounded-lg"
                        >
                          <ChevronUp className="w-3.5 h-3.5" />
                        </button>
                        <button
                          onClick={() => {
                            const nextIdx = (activeSearchMatchIndex + 1) % searchMatches.length;
                            setActiveSearchMatchIndex(nextIdx);
                            onJumpToPage(searchMatches[nextIdx].pageNumber);
                          }}
                          className="glass-pill-btn w-6 h-6 rounded-lg"
                        >
                          <ChevronDown className="w-3.5 h-3.5" />
                        </button>
                      </div>
                    </div>

                    <button
                      onClick={handleMarkSearchMatchesForRedaction}
                      className="glass-pill-btn w-full py-2 px-3 rounded-xl text-xs border-rose-500/40 text-rose-300 hover:!bg-rose-500/15"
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
                          className={`text-left rounded-xl p-2.5 text-xs transition border ${
                            idx === activeSearchMatchIndex
                              ? 'bg-[#22D3EE]/16 border-[#22D3EE]/50 text-[#E2E8F0]'
                              : 'bg-[#05070D]/45 border-white/5 text-[#94A3B8] hover:border-[#22D3EE]/25'
                          }`}
                        >
                          <div className="flex items-center justify-between text-[10px] font-mono text-[#22D3EE] mb-0.5">
                            <span>
                              {t.app.page} {m.pageNumber}
                              {m.source && m.source !== 'pdf' && (
                                <span className="ml-1.5 px-1 rounded bg-[#22D3EE]/15 uppercase">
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

            {/* PROPERTIES INSPECTOR */}
            {rightDockTab === 'properties' && (
              <>
                {/* Contextual Tip */}
                <div className="glass-well rounded-2xl p-3 text-[11px] text-[#94A3B8] leading-relaxed">
                  {activeTool === 'editText' && t.props.editTextHint}
                  {activeTool === 'addText' && t.props.addTextHint}
                  {activeTool === 'crop' && t.props.cropHint}
                  {activeTool === 'redactArea' && t.props.redactHint}
                  {!['editText', 'addText', 'crop', 'redactArea'].includes(activeTool) && (
                    <span>
                      {lang === 'vi' ? 'Công cụ' : 'Tool'}:{' '}
                      <strong className="text-[#22D3EE]">{t.tools[activeTool]}</strong>
                    </span>
                  )}
                </div>

                {/* Selected Image Inspector (Opacity, Rotation, 4-Edge Crop) */}
                {selectedImgObj && (
                  <div className="glass-well rounded-2xl p-3 space-y-2.5 border border-[#22D3EE]/35">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] uppercase tracking-wider font-semibold text-[#22D3EE]">
                        {lang === 'vi' ? 'Đang chọn Ảnh' : 'Selected Image'}
                      </span>
                      <button
                        onClick={() => deleteImageItem(selectedImgObj.id)}
                        className="glass-pill-btn w-6 h-6 rounded-lg text-rose-400"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
                    <div>
                      <div className="flex justify-between text-[11px] mb-0.5">
                        <span className="text-[#94A3B8]">{t.props.opacity}</span>
                        <span className="font-mono text-[#22D3EE]">
                          {Math.round(selectedImgObj.opacity * 100)}%
                        </span>
                      </div>
                      <input
                        type="range"
                        min={0.1}
                        max={1}
                        step={0.05}
                        value={selectedImgObj.opacity}
                        onPointerDown={() => pushUndoCheckpoint()}
                        onChange={(e) =>
                          updateImageItem(
                            selectedImgObj.id,
                            { opacity: Number(e.target.value) },
                            false
                          )
                        }
                        className="w-full accent-[#22D3EE]"
                      />
                    </div>
                    <div>
                      <div className="flex justify-between text-[11px] mb-0.5">
                        <span className="text-[#94A3B8]">{t.organizer.rotationAngle}</span>
                        <span className="font-mono text-[#22D3EE]">{selectedImgObj.rotation}°</span>
                      </div>
                      <input
                        type="range"
                        min={0}
                        max={355}
                        step={5}
                        value={selectedImgObj.rotation}
                        onPointerDown={() => pushUndoCheckpoint()}
                        onChange={(e) =>
                          updateImageItem(
                            selectedImgObj.id,
                            { rotation: Number(e.target.value) },
                            false
                          )
                        }
                        className="w-full accent-[#22D3EE]"
                      />
                    </div>
                    <div className="grid grid-cols-2 gap-2 pt-1">
                      {(['top', 'bottom', 'left', 'right'] as const).map((edge) => {
                        const val = selectedImgObj.crop?.[edge] ?? 0;
                        return (
                          <div key={edge}>
                            <div className="flex justify-between text-[10px]">
                              <span className="text-[#94A3B8] uppercase">Crop {edge[0]}</span>
                              <span className="font-mono text-[#22D3EE]">
                                {Math.round(val * 100)}%
                              </span>
                            </div>
                            <input
                              type="range"
                              min={0}
                              max={0.4}
                              step={0.02}
                              value={val}
                              onPointerDown={() => pushUndoCheckpoint()}
                              onChange={(e) =>
                                updateImageItem(
                                  selectedImgObj.id,
                                  {
                                    crop: {
                                      top: selectedImgObj.crop?.top ?? 0,
                                      right: selectedImgObj.crop?.right ?? 0,
                                      bottom: selectedImgObj.crop?.bottom ?? 0,
                                      left: selectedImgObj.crop?.left ?? 0,
                                      [edge]: Number(e.target.value),
                                    },
                                  },
                                  false
                                )
                              }
                              className="w-full accent-[#22D3EE]"
                            />
                          </div>
                        );
                      })}
                    </div>
                  </div>
                )}

                {/* Selected Signature Inspector */}
                {selectedSigObj && (
                  <div className="glass-well rounded-2xl p-3 space-y-2.5 border border-[#22D3EE]/35">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] uppercase tracking-wider font-semibold text-[#22D3EE]">
                        {lang === 'vi' ? 'Chữ ký đang chọn' : 'Selected Signature'}
                      </span>
                      <button
                        onClick={() => deletePlacedSignature(selectedSigObj.id)}
                        className="glass-pill-btn w-6 h-6 rounded-lg text-rose-400"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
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
                      className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs text-[#E2E8F0] focus:outline-none"
                    />
                    <label className="flex items-center justify-between text-xs text-[#CBD5E1] cursor-pointer">
                      <span>{t.signature.showTimestamp}</span>
                      <input
                        type="checkbox"
                        checked={selectedSigObj.showMetadataBadge}
                        onChange={(e) =>
                          updatePlacedSignature(selectedSigObj.id, {
                            showMetadataBadge: e.target.checked,
                          })
                        }
                        className="accent-[#22D3EE]"
                      />
                    </label>
                  </div>
                )}

                {/* Selected Custom Form Field Inspector */}
                {selectedFormObj && (
                  <div className="glass-well rounded-2xl p-3 space-y-2.5 border border-[#22D3EE]/35">
                    <div className="flex items-center justify-between">
                      <span className="text-[11px] uppercase tracking-wider font-semibold text-[#22D3EE]">
                        {lang === 'vi' ? 'Thuộc tính Ô biểu mẫu' : 'Form Field Properties'}
                      </span>
                      <button
                        onClick={() => deleteFormField(selectedFormObj.id)}
                        className="glass-pill-btn w-6 h-6 rounded-lg text-rose-400"
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    </div>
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
                        className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs font-mono text-[#E2E8F0] focus:outline-none"
                      />
                    </div>
                    <label className="flex items-center justify-between text-xs text-[#CBD5E1] cursor-pointer">
                      <span>{lang === 'vi' ? 'Bắt buộc (Required)' : 'Required'}</span>
                      <input
                        type="checkbox"
                        checked={Boolean(selectedFormObj.required)}
                        onChange={(e) =>
                          updateFormField(selectedFormObj.id, { required: e.target.checked })
                        }
                        className="accent-[#22D3EE]"
                      />
                    </label>
                    {selectedFormObj.type === 'text' && (
                      <label className="flex items-center justify-between text-xs text-[#CBD5E1] cursor-pointer">
                        <span>{lang === 'vi' ? 'Nhiều dòng (Multiline)' : 'Multiline'}</span>
                        <input
                          type="checkbox"
                          checked={Boolean(selectedFormObj.multiline)}
                          onChange={(e) =>
                            updateFormField(selectedFormObj.id, { multiline: e.target.checked })
                          }
                          className="accent-[#22D3EE]"
                        />
                      </label>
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
                          className="glass-well w-full rounded-xl p-2 text-xs text-[#E2E8F0] focus:outline-none"
                        />
                      </div>
                    )}
                  </div>
                )}

                {/* Form Data Actions when in Forms mode */}
                {mode === 'forms' && (
                  <div className="glass-well rounded-2xl p-3 space-y-2">
                    <div className="text-[10px] uppercase tracking-wider text-[#94A3B8]">
                      {lang === 'vi' ? 'Dữ liệu Biểu mẫu (JSON)' : 'Form Data (JSON)'}
                    </div>
                    <div className="grid grid-cols-2 gap-1.5">
                      <button
                        onClick={handleExportFormJson}
                        className="glass-pill-btn py-1.5 rounded-xl text-[11px]"
                      >
                        <Download className="w-3 h-3 text-[#22D3EE]" />
                        <span>{t.app.export}</span>
                      </button>
                      <button
                        onClick={handleImportFormJson}
                        className="glass-pill-btn py-1.5 rounded-xl text-[11px]"
                      >
                        <Upload className="w-3 h-3 text-[#3B82F6]" />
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
                  </div>
                )}

                {/* Color Palette + Selected Annotation Quick Delete */}
                <div>
                  <div className="flex items-center justify-between mb-2">
                    <label className="text-[11px] uppercase tracking-wider text-[#94A3B8]">
                      {selectedAnnObj
                        ? `${t.props.strokeColor} (${selectedAnnObj.kind})`
                        : t.props.strokeColor}
                    </label>
                    {selectedAnnObj && (
                      <button
                        onClick={() => deleteAnnotation(selectedAnnObj.id)}
                        className="glass-pill-btn w-6 h-6 rounded-lg text-rose-400"
                        title={t.app.delete}
                      >
                        <Trash2 className="w-3 h-3" />
                      </button>
                    )}
                  </div>
                  <div className="flex flex-wrap gap-2 items-center">
                    {SWATCHES.map((hex) => (
                      <button
                        key={hex}
                        onClick={() => applyStylePatch({ strokeColor: hex })}
                        className={`w-6 h-6 rounded-full transition border ${
                          activeStrokeColor === hex
                            ? 'scale-110 ring-2 ring-[#22D3EE] border-white'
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
                      className="w-6 h-6 rounded-full bg-transparent cursor-pointer border-0"
                    />
                  </div>
                </div>

                {/* Stroke Width & Opacity */}
                <div className="space-y-3">
                  <div>
                    <div className="flex justify-between text-xs mb-1">
                      <span className="text-[#94A3B8]">{t.props.strokeWidth}</span>
                      <span className="font-mono text-[#22D3EE]">{activeStrokeWidth}px</span>
                    </div>
                    <input
                      type="range"
                      min={1}
                      max={16}
                      step={0.5}
                      value={activeStrokeWidth}
                      onPointerDown={() => pushUndoCheckpoint()}
                      onChange={(e) =>
                        applyStylePatch({ strokeWidth: Number(e.target.value) }, false)
                      }
                      className="w-full accent-[#22D3EE]"
                    />
                  </div>

                  <div>
                    <div className="flex justify-between text-xs mb-1">
                      <span className="text-[#94A3B8]">{t.props.opacity}</span>
                      <span className="font-mono text-[#22D3EE]">
                        {Math.round(activeOpacity * 100)}%
                      </span>
                    </div>
                    <input
                      type="range"
                      min={0.15}
                      max={1}
                      step={0.05}
                      value={activeOpacity}
                      onPointerDown={() => pushUndoCheckpoint()}
                      onChange={(e) => applyStylePatch({ opacity: Number(e.target.value) }, false)}
                      className="w-full accent-[#22D3EE]"
                    />
                  </div>

                  <label className="flex items-center justify-between text-xs text-[#CBD5E1] cursor-pointer">
                    <span>{t.props.dashed}</span>
                    <input
                      type="checkbox"
                      checked={activeDashed}
                      onChange={(e) => applyStylePatch({ dashed: e.target.checked })}
                      className="accent-[#22D3EE]"
                    />
                  </label>
                </div>

                {/* Rich Typography & Text Box Studio */}
                <div className="pt-2 border-t border-white/10 space-y-3">
                  <div className="flex items-center justify-between">
                    <label className="text-[11px] uppercase tracking-wider text-[#22D3EE] font-semibold">
                      {selectedTextObj
                        ? selectedTextObj.isReplacement
                          ? lang === 'vi'
                            ? 'Đang sửa chữ gốc'
                            : 'Editing Existing Text'
                          : lang === 'vi'
                          ? 'Đang sửa hộp chữ'
                          : 'Editing Text Box'
                        : `${t.props.fontFamily} & ${t.props.fontSize}`}
                    </label>
                    {selectedTextObj && (
                      <div className="flex items-center gap-1">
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
                          className="glass-pill-btn w-6 h-6 rounded-lg"
                        >
                          <CopyPlus className="w-3 h-3 text-[#22D3EE]" />
                        </button>
                        {selectedTextObj.isReplacement && selectedTextObj.originalText !== undefined && (
                          <button
                            onClick={() =>
                              updateTextEdit(selectedTextObj.id, {
                                text: selectedTextObj.originalText,
                              })
                            }
                            className="glass-pill-btn w-6 h-6 rounded-lg text-amber-300"
                          >
                            <RotateCcw className="w-3 h-3" />
                          </button>
                        )}
                        <button
                          onClick={() => deleteTextEdit(selectedTextObj.id)}
                          className="glass-pill-btn w-6 h-6 rounded-lg text-rose-400"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    )}
                  </div>

                  {/* Font Family (Built-in + PC System Fonts + Imported .TTF/.OTF) */}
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
                      className="glass-pill-btn w-7 h-8 rounded-xl text-xs font-bold"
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
                      className="glass-well w-16 rounded-xl px-2 py-1.5 text-center text-xs font-mono text-[#E2E8F0] focus:outline-none"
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
                      className="glass-pill-btn w-7 h-8 rounded-xl text-xs font-bold"
                    >
                      A+
                    </button>
                    <select
                      value=""
                      onChange={(e) => {
                        if (e.target.value) applyStylePatch({ fontSize: Number(e.target.value) });
                      }}
                      className="glass-well flex-1 h-8 rounded-xl px-1.5 text-[11px] font-mono text-[#94A3B8] focus:outline-none"
                    >
                      <option value="">Size...</option>
                      {[8, 10, 11, 12, 14, 16, 18, 22, 28, 36, 48, 72].map((sz) => (
                        <option key={sz} value={sz} className="bg-[#090E1A] text-[#E2E8F0]">
                          {sz} pt
                        </option>
                      ))}
                    </select>
                  </div>

                  {/* B / I / U / S */}
                  <div className="grid grid-cols-4 gap-1.5">
                    <button
                      data-active={selectedTextObj?.bold ?? toolStyle.bold}
                      onClick={() =>
                        applyStylePatch({ bold: !(selectedTextObj?.bold ?? toolStyle.bold) })
                      }
                      className="glass-pill-btn py-1.5 rounded-xl text-xs font-bold"
                    >
                      B
                    </button>
                    <button
                      data-active={selectedTextObj?.italic ?? toolStyle.italic}
                      onClick={() =>
                        applyStylePatch({ italic: !(selectedTextObj?.italic ?? toolStyle.italic) })
                      }
                      className="glass-pill-btn py-1.5 rounded-xl text-xs italic"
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
                      className="glass-pill-btn py-1.5 rounded-xl text-xs underline"
                    >
                      U
                    </button>
                    <button
                      data-active={selectedTextObj?.strikethrough ?? toolStyle.strikethrough}
                      onClick={() =>
                        applyStylePatch({
                          strikethrough: !(selectedTextObj?.strikethrough ?? toolStyle.strikethrough),
                        })
                      }
                      className="glass-pill-btn py-1.5 rounded-xl text-xs line-through"
                    >
                      S
                    </button>
                  </div>

                  {/* Alignment + Case Transform */}
                  <div className="grid grid-cols-3 gap-1.5">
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
                        className="glass-pill-btn py-1.5 rounded-xl"
                      >
                        {icon}
                      </button>
                    ))}
                  </div>

                  <div className="grid grid-cols-4 gap-1">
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
                        className="glass-pill-btn py-1 rounded-lg text-[11px] font-mono"
                      >
                        {lbl}
                      </button>
                    ))}
                  </div>

                  {/* Text Color */}
                  <div>
                    <label className="text-[10px] uppercase tracking-wider text-[#94A3B8] block mb-1.5">
                      {lang === 'vi' ? 'Màu chữ' : 'Text Color'}
                    </label>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {['#0F172A', '#1E3A8A', '#0284C7', '#059669', '#DC2626', '#D97706', '#E2E8F0'].map(
                        (hex) => (
                          <button
                            key={hex}
                            onClick={() => applyStylePatch({ textColor: hex })}
                            className={`w-5 h-5 rounded-full border ${
                              (selectedTextObj?.color ?? toolStyle.textColor) === hex
                                ? 'ring-2 ring-[#22D3EE] border-white scale-110'
                                : 'border-white/25'
                            }`}
                            style={{ backgroundColor: hex }}
                          />
                        )
                      )}
                      <input
                        type="color"
                        value={selectedTextObj?.color ?? toolStyle.textColor}
                        onFocus={() => pushUndoCheckpoint()}
                        onChange={(e) => applyStylePatch({ textColor: e.target.value }, false)}
                        className="w-5 h-5 rounded-full bg-transparent cursor-pointer border-0"
                      />
                    </div>
                  </div>

                  {/* Box Background Fill */}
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
                        className="glass-pill-btn px-2 py-0.5 rounded-lg text-[10px]"
                      >
                        {lang === 'vi' ? 'Trong suốt' : 'None'}
                      </button>
                    </div>
                    <div className="flex flex-wrap items-center gap-1.5">
                      {['#FFFFFF', '#F8FAFC', '#FEF9C3', '#E0F2FE', '#05070D'].map((hex) => (
                        <button
                          key={hex}
                          onClick={() => applyStylePatch({ textBackgroundColor: hex })}
                          className={`w-5 h-5 rounded-md border ${
                            (selectedTextObj?.backgroundColor ?? toolStyle.textBackgroundColor) ===
                            hex
                              ? 'ring-2 ring-[#22D3EE] border-white'
                              : 'border-white/25'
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

                  {/* Line Height, Letter Spacing, Border & Rotation */}
                  <div className="space-y-2 pt-1">
                    <div>
                      <div className="flex justify-between text-[11px] mb-0.5">
                        <span className="text-[#94A3B8]">
                          {lang === 'vi' ? 'Giãn dòng' : 'Line Height'}
                        </span>
                        <span className="font-mono text-[#22D3EE]">
                          {(selectedTextObj?.lineHeight ?? toolStyle.lineHeight).toFixed(2)}×
                        </span>
                      </div>
                      <input
                        type="range"
                        min={1}
                        max={2.4}
                        step={0.05}
                        value={selectedTextObj?.lineHeight ?? toolStyle.lineHeight}
                        onPointerDown={() => pushUndoCheckpoint()}
                        onChange={(e) =>
                          applyStylePatch({ lineHeight: Number(e.target.value) }, false)
                        }
                        className="w-full accent-[#22D3EE]"
                      />
                    </div>

                    <div>
                      <div className="flex justify-between text-[11px] mb-0.5">
                        <span className="text-[#94A3B8]">
                          {lang === 'vi' ? 'Giãn chữ' : 'Letter Spacing'}
                        </span>
                        <span className="font-mono text-[#22D3EE]">
                          {selectedTextObj?.letterSpacing ?? toolStyle.letterSpacing}pt
                        </span>
                      </div>
                      <input
                        type="range"
                        min={-1}
                        max={8}
                        step={0.5}
                        value={selectedTextObj?.letterSpacing ?? toolStyle.letterSpacing}
                        onPointerDown={() => pushUndoCheckpoint()}
                        onChange={(e) =>
                          applyStylePatch({ letterSpacing: Number(e.target.value) }, false)
                        }
                        className="w-full accent-[#22D3EE]"
                      />
                    </div>

                    <div className="grid grid-cols-2 gap-2">
                      <div>
                        <div className="flex justify-between text-[11px] mb-0.5">
                          <span className="text-[#94A3B8]">
                            {lang === 'vi' ? 'Viền hộp' : 'Border'}
                          </span>
                          <span className="font-mono text-[#22D3EE]">
                            {selectedTextObj?.borderWidth ?? toolStyle.textBorderWidth}px
                          </span>
                        </div>
                        <input
                          type="range"
                          min={0}
                          max={6}
                          step={1}
                          value={selectedTextObj?.borderWidth ?? toolStyle.textBorderWidth}
                          onPointerDown={() => pushUndoCheckpoint()}
                          onChange={(e) =>
                            applyStylePatch({ textBorderWidth: Number(e.target.value) }, false)
                          }
                          className="w-full accent-[#22D3EE]"
                        />
                      </div>
                      <div>
                        <div className="flex justify-between text-[11px] mb-0.5">
                          <span className="text-[#94A3B8]">
                            {lang === 'vi' ? 'Đệm' : 'Padding'}
                          </span>
                          <span className="font-mono text-[#22D3EE]">
                            {selectedTextObj?.padding ?? toolStyle.textPadding}px
                          </span>
                        </div>
                        <input
                          type="range"
                          min={0}
                          max={16}
                          step={1}
                          value={selectedTextObj?.padding ?? toolStyle.textPadding}
                          onPointerDown={() => pushUndoCheckpoint()}
                          onChange={(e) =>
                            applyStylePatch({ textPadding: Number(e.target.value) }, false)
                          }
                          className="w-full accent-[#22D3EE]"
                        />
                      </div>
                    </div>

                    <div>
                      <div className="flex justify-between text-[11px] mb-0.5">
                        <span className="text-[#94A3B8]">
                          {lang === 'vi' ? 'Xoay góc hộp chữ' : 'Text Rotation'}
                        </span>
                        <span className="font-mono text-[#22D3EE]">
                          {selectedTextObj?.rotation ?? toolStyle.textRotation}°
                        </span>
                      </div>
                      <input
                        type="range"
                        min={-180}
                        max={180}
                        step={5}
                        value={selectedTextObj?.rotation ?? toolStyle.textRotation}
                        onPointerDown={() => pushUndoCheckpoint()}
                        onChange={(e) =>
                          applyStylePatch({ textRotation: Number(e.target.value) }, false)
                        }
                        className="w-full accent-[#22D3EE]"
                      />
                    </div>
                  </div>
                </div>

                {/* Stamp Presets + Custom Image Stamp */}
                {activeTool === 'stamp' && (
                  <div className="pt-2 border-t border-white/10 space-y-2">
                    <label className="text-[11px] uppercase tracking-wider text-[#94A3B8] block">
                      {t.props.stampSelect}
                    </label>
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
                          className={`px-3 py-1.5 rounded-xl text-xs font-bold tracking-wide text-left border transition ${
                            toolStyle.stampPreset === sp.id && !toolStyle.stampImageDataUrl
                              ? 'bg-white/10 border-[#22D3EE]'
                              : 'bg-[#05070D]/40 border-white/10 hover:border-white/25'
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
                        updateToolStyle({ customStampText: e.target.value, stampImageDataUrl: undefined })
                      }
                      placeholder={t.props.customStamp}
                      className="glass-well w-full rounded-xl px-3 py-1.5 text-xs text-[#E2E8F0] focus:outline-none"
                    />
                    <label className="glass-pill-btn w-full py-2 rounded-xl text-xs cursor-pointer">
                      <ImagePlus className="w-3.5 h-3.5 text-[#22D3EE]" />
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
                  </div>
                )}

                {/* Measurement Unit Calibration */}
                {activeTool.startsWith('measure') && (
                  <div className="pt-2 border-t border-white/10 space-y-2">
                    <label className="text-[11px] uppercase tracking-wider text-[#94A3B8] block">
                      {t.props.measureUnit} & {t.props.measureScale}
                    </label>
                    <div className="grid grid-cols-5 gap-1">
                      {(['mm', 'cm', 'm', 'in', 'pt'] as MeasureUnit[]).map((u) => (
                        <button
                          key={u}
                          data-active={toolStyle.measureUnit === u}
                          onClick={() => updateToolStyle({ measureUnit: u })}
                          className="glass-pill-btn py-1 rounded-lg text-[11px] font-mono"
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
                        className="glass-well w-24 rounded-xl px-2 py-1 text-xs font-mono text-[#22D3EE]"
                      />
                    </div>
                  </div>
                )}

                {/* Author Profile & Flatten Option */}
                <div className="pt-2 border-t border-white/10 space-y-2.5">
                  <div>
                    <label className="text-[10px] uppercase tracking-wider text-[#94A3B8] flex items-center gap-1 mb-1">
                      <User className="w-3 h-3 text-[#22D3EE]" />
                      <span>{lang === 'vi' ? 'Tên tác giả chú thích' : 'Annotation Author'}</span>
                    </label>
                    <input
                      value={authorName}
                      onChange={(e) => setAuthorName(e.target.value)}
                      className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs text-[#E2E8F0] focus:outline-none"
                    />
                  </div>
                  <label className="flex items-center justify-between text-xs text-[#CBD5E1] cursor-pointer">
                    <span>{t.docks.flattenAnnotations}</span>
                    <input
                      type="checkbox"
                      checked={toolStyle.flattenOnSave}
                      onChange={(e) => updateToolStyle({ flattenOnSave: e.target.checked })}
                      className="accent-[#22D3EE]"
                    />
                  </label>
                </div>
              </>
            )}

            {/* SECURITY, DIGITAL SIGNATURES & REDACTION SIDEBAR */}
            {rightDockTab === 'security' && (
              <>
                {/* Embedded PKCS#7 / PAdES Digital Signatures Summary */}
                <div className="glass-well rounded-2xl p-3 space-y-2">
                  <div className="flex items-center justify-between">
                    <span className="text-xs font-semibold text-[#E2E8F0] flex items-center gap-1.5">
                      <ShieldCheck className="w-3.5 h-3.5 text-[#22D3EE]" />
                      <span>
                        {lang === 'vi' ? 'Chữ ký số (PKCS#7/PAdES)' : 'Digital Signatures'}
                      </span>
                    </span>
                    <span className="text-[10px] font-mono text-[#22D3EE]">
                      {digitalSigs.length}
                    </span>
                  </div>
                  {digitalSigs.length === 0 ? (
                    <p className="text-[11px] text-[#64748B]">
                      {lang === 'vi'
                        ? 'Tài liệu chưa có chữ ký số mật mã.'
                        : 'No cryptographic signatures embedded.'}
                    </p>
                  ) : (
                    <div className="space-y-1.5">
                      {digitalSigs.map((sig) => (
                        <div
                          key={sig.id}
                          className={`rounded-xl p-2 border text-[11px] ${
                            sig.signatureIntact && sig.coversWholeDocument
                              ? 'bg-emerald-500/10 border-emerald-400/40 text-emerald-200'
                              : 'bg-rose-500/10 border-rose-400/40 text-rose-200'
                          }`}
                        >
                          <div className="font-semibold truncate">{sig.signerName}</div>
                          <div className="text-[10px] opacity-80">
                            {sig.isPades ? 'PAdES-B-B' : 'PKCS#7'} •{' '}
                            {sig.signatureIntact
                              ? sig.coversWholeDocument
                                ? lang === 'vi'
                                  ? 'Hợp lệ & Nguyên vẹn'
                                  : 'Valid & Intact'
                                : lang === 'vi'
                                ? 'Đã sửa sau khi ký'
                                : 'Modified after signing'
                              : lang === 'vi'
                              ? 'Chữ ký không hợp lệ'
                              : 'Invalid signature'}
                          </div>
                        </div>
                      ))}
                    </div>
                  )}
                  <button
                    onClick={() => setActiveModal('signature')}
                    className="glass-pill-btn w-full py-1.5 rounded-xl text-[11px] text-[#22D3EE]"
                  >
                    {lang === 'vi' ? 'Ký số chứng thư .P12 / PAdES...' : 'Sign with .P12 / PAdES...'}
                  </button>
                </div>

                {/* Regex Auto Scan */}
                <div className="glass-well rounded-2xl p-3 space-y-2">
                  <div className="text-xs font-semibold text-[#E2E8F0]">
                    {t.security.regexRedactTitle}
                  </div>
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
                </div>

                <div>
                  <label className="text-[11px] uppercase tracking-wider text-[#94A3B8] block mb-1.5">
                    Overlay Label
                  </label>
                  <input
                    value={toolStyle.redactionOverlayText}
                    onChange={(e) => updateToolStyle({ redactionOverlayText: e.target.value })}
                    className="glass-well w-full rounded-xl px-3 py-1.5 text-xs font-mono text-[#E2E8F0] focus:outline-none"
                  />
                </div>

                <label className="flex items-center justify-between gap-2 text-[11px] text-[#CBD5E1] cursor-pointer">
                  <span>
                    {lang === 'vi'
                      ? 'Đốt cứng Raster 250 DPI (xóa cả ảnh scan)'
                      : '250 DPI Raster-Burn (purges scanned images)'}
                  </span>
                  <input
                    type="checkbox"
                    checked={rasterBurnRedaction}
                    onChange={(e) => setRasterBurnRedaction(e.target.checked)}
                    className="accent-rose-400 shrink-0"
                  />
                </label>

                <div className="space-y-1.5">
                  <div className="text-xs font-semibold text-[#94A3B8]">
                    {lang === 'vi' ? 'Vùng chờ che xóa' : 'Pending Redactions'} (
                    {activeTab.edits.redactions.length})
                  </div>
                  {activeTab.edits.redactions.map((mark) => (
                    <div
                      key={mark.id}
                      onClick={() => onJumpToPage(mark.pageNumber)}
                      className="glass-well rounded-xl px-2.5 py-2 flex items-center justify-between gap-2 text-xs cursor-pointer"
                    >
                      <div className="min-w-0">
                        <span className="text-[10px] font-mono text-rose-400 mr-1.5">
                          p.{mark.pageNumber}
                        </span>
                        <span className="text-[#E2E8F0] truncate">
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
                  <div className="space-y-2 pt-2 border-t border-white/10">
                    <p className="text-[11px] text-rose-300/90 leading-relaxed">
                      {t.props.redactWarning}
                    </p>
                    <button
                      disabled={redacting}
                      onClick={handleApplyPermanentRedactions}
                      className="w-full py-2.5 px-3 rounded-2xl text-xs font-semibold bg-gradient-to-r from-rose-500 to-rose-600 text-white shadow-[0_8px_24px_-6px_rgba(244,63,94,0.6)] hover:brightness-110 transition"
                    >
                      {redacting ? '...' : t.props.saveRedactedCopy}
                    </button>
                  </div>
                )}

                <button
                  onClick={() => setActiveModal('security')}
                  className="glass-pill-btn w-full py-2.5 rounded-2xl text-xs font-medium mt-auto"
                >
                  <Lock className="w-3.5 h-3.5 text-[#22D3EE]" />
                  <span>{t.security.title}</span>
                </button>
              </>
            )}

            {/* OCR SIDEBAR */}
            {rightDockTab === 'ocr' && (
              <div className="space-y-3">
                <div className="glass-well rounded-2xl p-3.5 text-xs text-[#94A3B8] leading-relaxed">
                  {t.ocr.resultPlaceholder}
                </div>
                <div className="text-xs text-[#E2E8F0]">
                  {lang === 'vi' ? 'Số trang đã nhúng OCR' : 'Active Searchable OCR Pages'}:{' '}
                  <span className="font-mono text-[#22D3EE]">
                    {Object.keys(activeTab.edits.ocrLayers).length}
                  </span>
                </div>
                <button
                  onClick={() => setActiveModal('ocr')}
                  className="glass-cta-btn w-full py-2.5 rounded-2xl text-xs"
                >
                  <ScanText className="w-4 h-4" />
                  <span>{t.ocr.title}</span>
                </button>
              </div>
            )}
          </div>
        </div>
      )}

      {/* Slim Right Glass Rail */}
      <div className="glass-island rounded-2xl p-1.5 flex flex-col items-center gap-1.5 pointer-events-auto">
        {dockTabs.map((item) => {
          const isActive = rightDockOpen && rightDockTab === item.id;
          return (
            <button
              key={item.id}
              data-active={isActive}
              onClick={() => {
                if (isActive) setRightDock(false);
                else setRightDock(true, item.id);
              }}
              title={item.label}
              className="glass-pill-btn relative w-9 h-9 rounded-xl"
            >
              {item.icon}
              {item.badge !== undefined && item.badge > 0 && (
                <span className="absolute -top-1 -right-1 min-w-[16px] h-4 px-1 rounded-full bg-[#3B82F6] text-white text-[9px] font-bold flex items-center justify-center">
                  {item.badge > 99 ? '99+' : item.badge}
                </span>
              )}
            </button>
          );
        })}

        <div className="w-5 h-px bg-white/10 my-0.5" />

        <button
          onClick={() => setRightDock(!rightDockOpen)}
          className="glass-pill-btn w-9 h-9 rounded-xl"
          title="Toggle Inspector"
        >
          {rightDockOpen ? (
            <ChevronRight className="w-4 h-4" />
          ) : (
            <ChevronLeft className="w-4 h-4" />
          )}
        </button>
      </div>
    </aside>
  );
};
