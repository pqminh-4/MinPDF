import React, { useEffect, useRef, useState } from 'react';
import {
  CheckCircle2,
  Copy,
  Cpu,
  FileDown,
  HardDrive,
  Layers,
  ScanText,
  Square,
  X,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { getOrLoadPdfProxy } from '@/services/pdf/documentActions';
import { parsePageRange } from '@/services/pdf/pdfSerializer';
import {
  canUseWinRtForLanguage,
  runOcrOnPages,
  terminateOcrWorker,
  type OcrEnginePreference,
  type OcrLanguageOption,
  type OcrProgressEvent,
} from '@/services/ocr/ocrService';
import {
  getPlatformBridge,
  type WinRtOcrEnvInfo,
} from '@/services/platform/platformBridge';
import { GlassModalShell } from '@/components/common/GlassModalShell';
import type { OcrPageResult } from '@/types/pdf';

export const OcrStudioModal: React.FC = () => {
  const { t, lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const setOcrPageResult = useWorkspaceStore((s) => s.setOcrPageResult);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const activeTab = useActiveTab();

  const [language, setLanguage] = useState<OcrLanguageOption>('vie+eng');
  const [enginePreference, setEnginePreference] = useState<OcrEnginePreference>('auto');
  const [winrtEnv, setWinrtEnv] = useState<WinRtOcrEnvInfo>({
    available: false,
    languages: [],
    hasVietnamese: false,
    hasEnglish: false,
  });
  const [scope, setScope] = useState<'current' | 'range' | 'all'>('current');
  const [customRange, setCustomRange] = useState('1-3');
  const [running, setRunning] = useState(false);
  const [progress, setProgress] = useState<OcrProgressEvent | null>(null);
  const [ocrPayload, setOcrPayload] = useState<{
    tabId: string;
    byteVersion: number;
    results: OcrPageResult[];
    combinedText: string;
  } | null>(null);
  const abortRef = useRef<AbortController | null>(null);

  // P0-05 & P1-17: Reset OCR results when switching tab/reloading & abort running OCR on close/Esc/unmount
  useEffect(() => {
    setOcrPayload(null);
    setProgress(null);
  }, [activeTab?.id, activeTab?.byteVersion]);

  useEffect(() => {
    if (activeModal !== 'ocr') {
      if (abortRef.current) {
        abortRef.current.abort();
        abortRef.current = null;
        void terminateOcrWorker();
      }
      return;
    }
    let cancelled = false;
    void getPlatformBridge()
      .inspectWinRtOcrEnv()
      .then((env) => {
        if (!cancelled) setWinrtEnv(env);
      });
    return () => {
      cancelled = true;
      if (abortRef.current) {
        abortRef.current.abort();
        abortRef.current = null;
        void terminateOcrWorker();
      }
    };
  }, [activeModal]);

  const results =
    ocrPayload &&
    activeTab &&
    ocrPayload.tabId === activeTab.id &&
    ocrPayload.byteVersion === activeTab.byteVersion
      ? ocrPayload.results
      : [];
  const combinedText =
    ocrPayload &&
    activeTab &&
    ocrPayload.tabId === activeTab.id &&
    ocrPayload.byteVersion === activeTab.byteVersion
      ? ocrPayload.combinedText
      : '';

  if (activeModal !== 'ocr' || !activeTab) return null;

  const isDesktop = getPlatformBridge().isDesktop;
  const willAutoUseWinRt = isDesktop && canUseWinRtForLanguage(winrtEnv, language);

  const activePages = activeTab.edits.pages.filter((p) => !p.deleted);

  const handleRunOcr = async () => {
    const sourceTabId = activeTab.id;
    const sourceByteVersion = activeTab.byteVersion;
    const controller = new AbortController();
    abortRef.current = controller;
    setRunning(true);
    setProgress({
      pageNumber: 1,
      totalPages: 1,
      status: lang === 'vi' ? 'Đang nạp mô hình OCR ngoại tuyến...' : 'Loading offline OCR model...',
      progress: 0,
    });
    try {
      const doc = await getOrLoadPdfProxy(activeTab);
      let targets: number[];
      if (scope === 'current') {
        targets = [activeTab.currentPage];
      } else if (scope === 'range') {
        targets = Array.from(parsePageRange(customRange, activePages.length)).sort((a, b) => a - b);
        if (targets.length === 0) targets = [activeTab.currentPage];
      } else {
        targets = activePages.map((_, i) => i + 1);
      }

      const out = await runOcrOnPages(
        doc,
        activePages,
        targets,
        language,
        (ev) => setProgress(ev),
        controller.signal,
        enginePreference
      );
      const md = out
        .map(
          (r) =>
            `## ${lang === 'vi' ? 'Trang' : 'Page'} ${r.pageNumber} (${r.confidence}%)\n\n${r.text}`
        )
        .join('\n\n---\n\n');
      setOcrPayload({
        tabId: sourceTabId,
        byteVersion: sourceByteVersion,
        results: out,
        combinedText: md,
      });
      pushToast(t.notifications.ocrComplete, 'emerald');
    } catch (err) {
      if ((err as DOMException)?.name === 'AbortError') {
        pushToast(lang === 'vi' ? 'Đã hủy tiến trình quét OCR' : 'OCR cancelled', 'amber');
      } else {
        pushToast(err instanceof Error ? err.message : String(err), 'rose');
      }
    } finally {
      abortRef.current = null;
      setRunning(false);
    }
  };

  const handleCancelOcr = () => {
    abortRef.current?.abort();
  };

  const handleEmbedSearchableLayer = () => {
    if (
      !ocrPayload ||
      ocrPayload.tabId !== activeTab.id ||
      ocrPayload.byteVersion !== activeTab.byteVersion ||
      results.length === 0
    ) {
      return;
    }
    for (const r of results) {
      setOcrPageResult(r.pageNumber, r);
    }
    pushToast(t.notifications.ocrInjected, 'emerald');
  };

  const handleCopy = async () => {
    if (!combinedText) return;
    try {
      await navigator.clipboard.writeText(combinedText);
      pushToast(t.notifications.copied, 'cyan');
    } catch {
      pushToast(
        lang === 'vi' ? 'Không thể sao chép vào bộ nhớ tạm' : 'Clipboard copy failed',
        'rose'
      );
    }
  };

  const handleExportMd = async () => {
    if (!combinedText) return;
    try {
      const bytes = new TextEncoder().encode(combinedText);
      const saved = await getPlatformBridge().saveBinaryFile(
        `${activeTab.name.replace(/\.pdf$/i, '')}_ocr.md`,
        bytes,
        'text/markdown'
      );
      if (saved) pushToast(t.notifications.savedSuccess, 'emerald');
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'rose');
    }
  };

  return (
    <GlassModalShell
      open={activeModal === 'ocr'}
      onClose={() => {
        if (!running) setActiveModal(null);
      }}
      closeOnBackdrop={!running}
      closeOnEscape={!running}
      ariaLabel={t.ocr.title}
      maxWidthClass="max-w-3xl"
      containerClassName="max-h-[85vh] rounded-[26px] flex flex-col"
    >
        <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-white/[0.045] border border-white/[0.09] flex items-center justify-center">
              <ScanText className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <div>
              <h2 className="text-sm font-semibold text-[#F8FAFC]">{t.ocr.title}</h2>
              <div className="flex items-center gap-1.5 text-[10.5px] text-emerald-300/90 font-mono mt-0.5">
                {winrtEnv.available ? <Cpu className="w-3 h-3" /> : <HardDrive className="w-3 h-3" />}
                <span>
                  {winrtEnv.available
                    ? lang === 'vi'
                      ? `Windows WinRT OCR (${winrtEnv.languages.slice(0, 3).join(', ')}) + Tesseract.js Ngoại tuyến`
                      : `Windows WinRT OCR (${winrtEnv.languages.slice(0, 3).join(', ')}) + Offline Tesseract.js`
                    : lang === 'vi'
                    ? 'Đóng gói 100% Ngoại tuyến (Local WASM + vie/eng.traineddata.gz)'
                    : '100% Bundled Offline Engine (Local WASM + vie/eng.traineddata.gz)'}
                </span>
              </div>
            </div>
          </div>
          <button
            disabled={running}
            onClick={() => setActiveModal(null)}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="p-6 space-y-4 flex-1 overflow-y-auto">
          <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
            <div className="glass-well rounded-2xl p-3.5 space-y-1.5">
              <label className="text-[11px] uppercase tracking-wider text-[#94A3B8] block">
                {t.ocr.languageLabel}
              </label>
              <select
                value={language}
                disabled={running}
                onChange={(e) => setLanguage(e.target.value as OcrLanguageOption)}
                className="obsidian-select w-full text-xs rounded-xl px-3 py-2"
              >
                <option value="vie+eng" className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]">{t.ocr.langVieEng}</option>
                <option value="vie" className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]">{t.ocr.langVie}</option>
                <option value="eng" className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]">{t.ocr.langEng}</option>
              </select>
            </div>

            <div className="glass-well rounded-2xl p-3.5 space-y-1.5">
              <label className="text-[11px] uppercase tracking-wider text-[#94A3B8] block">
                {lang === 'vi' ? 'Động cơ OCR' : 'OCR Engine'}
              </label>
              <select
                value={enginePreference}
                disabled={running}
                onChange={(e) => setEnginePreference(e.target.value as OcrEnginePreference)}
                className="obsidian-select w-full text-xs rounded-xl px-3 py-2"
              >
                <option value="auto" className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]">
                  {lang === 'vi'
                    ? `Tự động (${willAutoUseWinRt ? 'WinRT' : 'Tesseract'})`
                    : `Auto (${willAutoUseWinRt ? 'WinRT' : 'Tesseract'})`}
                </option>
                <option
                  value="winrt"
                  disabled={!isDesktop || !winrtEnv.available}
                  className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]"
                >
                  {lang === 'vi' ? 'Windows WinRT (Bản địa)' : 'Windows WinRT (Native)'}
                </option>
                <option value="tesseract" className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]">
                  Tesseract.js WASM (Offline)
                </option>
              </select>
              {isDesktop && winrtEnv.available && !winrtEnv.hasVietnamese && language !== 'eng' && (
                <div className="text-[10px] text-[#94A3B8] leading-snug">
                  {lang === 'vi'
                    ? 'Windows chưa có gói vi-VN — chế độ Tự động dùng Tesseract ngoại tuyến.'
                    : 'No vi-VN Windows pack — Auto uses bundled offline Tesseract.'}
                </div>
              )}
            </div>
          </div>

          <div className="glass-well rounded-2xl p-3.5 space-y-2">
            <label className="text-[11px] uppercase tracking-wider text-[#94A3B8] block">
              {t.ocr.scopeLabel}
            </label>
            <div className="grid grid-cols-3 gap-2">
              <button
                disabled={running}
                data-active={scope === 'current'}
                onClick={() => setScope('current')}
                className="glass-pill-btn py-1.5 px-2.5 rounded-xl text-[11px]"
              >
                {t.ocr.scopeCurrent} ({activeTab.currentPage})
              </button>
              <button
                disabled={running}
                data-active={scope === 'range'}
                onClick={() => setScope('range')}
                className="glass-pill-btn py-1.5 px-2.5 rounded-xl text-[11px]"
              >
                {lang === 'vi' ? 'Khoảng trang' : 'Range'}
              </button>
              <button
                disabled={running}
                data-active={scope === 'all'}
                onClick={() => setScope('all')}
                className="glass-pill-btn py-1.5 px-2.5 rounded-xl text-[11px]"
              >
                {t.ocr.scopeAll} ({activePages.length})
              </button>
            </div>
            {scope === 'range' && (
              <input
                value={customRange}
                disabled={running}
                onChange={(e) => setCustomRange(e.target.value)}
                placeholder="1-3, 5"
                className="obsidian-input w-full rounded-xl px-2.5 py-1.5 text-xs font-mono text-[var(--accent-primary)]"
              />
            )}
          </div>

          {running && progress && (
            <div className="glass-well rounded-2xl p-4 relative overflow-hidden space-y-2">
              <div className="absolute inset-x-0 top-0 h-0.5 bg-gradient-to-r from-transparent via-[var(--accent-primary)] to-transparent animate-pulse" />
              <div className="flex items-center justify-between text-xs">
                <span className="text-[var(--accent-primary)] font-medium">
                  {t.ocr.running} ({progress.pageNumber}/{progress.totalPages}) — {progress.status}
                </span>
                <span className="font-mono text-[#E2E8F0]">
                  {Math.round(progress.progress * 100)}%
                </span>
              </div>
              <div className="w-full h-2 rounded-full bg-[var(--surface-subtle)] overflow-hidden">
                <div
                  className="h-full bg-gradient-to-r from-[var(--accent-primary)] to-[var(--accent-secondary)] transition-all duration-200"
                  style={{ width: `${Math.max(4, Math.round(progress.progress * 100))}%` }}
                />
              </div>
            </div>
          )}

          <div className="space-y-2">
            <textarea
              value={combinedText}
              onChange={(e) => {
                const nextText = e.target.value;
                setOcrPayload((prev) =>
                  prev
                    ? { ...prev, combinedText: nextText }
                    : {
                        tabId: activeTab.id,
                        byteVersion: activeTab.byteVersion,
                        results: [],
                        combinedText: nextText,
                      }
                );
              }}
              rows={10}
              placeholder={t.ocr.resultPlaceholder}
              className="glass-well w-full rounded-2xl p-4 text-xs font-mono text-[#E2E8F0] placeholder:text-[#64748B] focus:outline-none leading-relaxed"
            />
          </div>

          <div className="flex flex-wrap items-center justify-between gap-2">
            <div className="flex items-center gap-2">
              <button
                disabled={running}
                onClick={handleRunOcr}
                className="glass-cta-btn px-5 py-2.5 rounded-2xl text-xs"
              >
                <ScanText className="w-4 h-4" />
                <span>{running ? t.ocr.running : t.ocr.runOcr}</span>
              </button>
              {running && (
                <button
                  onClick={handleCancelOcr}
                  className="glass-pill-btn px-4 py-2.5 rounded-2xl text-xs text-rose-300 border-rose-500/40 hover:!bg-rose-500/20"
                >
                  <Square className="w-3.5 h-3.5 fill-current" />
                  <span>{t.app.cancel}</span>
                </button>
              )}
            </div>

            <div className="flex flex-wrap items-center gap-2">
              <button
                disabled={results.length === 0}
                onClick={handleEmbedSearchableLayer}
                className="glass-pill-btn px-3.5 py-2 rounded-xl text-xs border-emerald-400/40 text-emerald-300"
              >
                <Layers className="w-3.5 h-3.5" />
                <span>{t.ocr.injectSearchable}</span>
              </button>
              <button
                disabled={!combinedText}
                onClick={handleCopy}
                className="glass-pill-btn px-3 py-2 rounded-xl text-xs"
              >
                <Copy className="w-3.5 h-3.5" />
                <span>{t.ocr.copyText}</span>
              </button>
              <button
                disabled={!combinedText}
                onClick={handleExportMd}
                className="glass-pill-btn px-3 py-2 rounded-xl text-xs"
              >
                <FileDown className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                <span>{t.ocr.exportMarkdown}</span>
              </button>
            </div>
          </div>

          {results.length > 0 && (
            <div className="flex flex-wrap items-center justify-between gap-2 text-xs text-emerald-400">
              <div className="flex items-center gap-2">
                <CheckCircle2 className="w-4 h-4" />
                <span>
                  {lang === 'vi'
                    ? `Đã nhận diện ${results.reduce((acc, r) => acc + r.words.length, 0)} từ trên ${results.length} trang.`
                    : `Recognized ${results.reduce((acc, r) => acc + r.words.length, 0)} words across ${results.length} page(s).`}
                </span>
              </div>
              {results[0]?.engineName && (
                <span className="px-2 py-0.5 rounded-full text-[10px] font-mono bg-[var(--surface-card)] border border-[var(--border-hairline)] text-[var(--accent-primary)]">
                  {results[0].engineName}
                </span>
              )}
            </div>
          )}
        </div>
    </GlassModalShell>
  );
};
