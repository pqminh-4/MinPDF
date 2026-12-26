import React, { useEffect, useMemo, useRef, useState } from 'react';
import {
  Check,
  ChevronDown,
  FolderPlus,
  HardDrive,
  RefreshCw,
  Search,
  Sparkles,
  Trash2,
  Type,
  X,
} from 'lucide-react';
import type { CustomFontRecord, FontFamilyChoice, SystemFontFamily } from '@/types/pdf';
import {
  ensureFontLoadedForDisplay,
  getCustomFontRecords,
  getDisplayFontLabel,
  getSystemFontFamilies,
  importCustomFontsFromDisk,
  initFontRegistry,
  isBuiltinFontFamily,
  refreshSystemFonts,
  removeCustomFont,
  resolveCssFontFamily,
  subscribeFontRegistry,
  supportsBrowserLocalFonts,
} from '@/services/fonts/fontRegistryService';
import { getPlatformBridge } from '@/services/platform/platformBridge';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';

interface FontPickerProps {
  value: FontFamilyChoice;
  onChange: (family: FontFamilyChoice) => void;
  variant?: 'panel' | 'compact';
  showBuiltinQuickButtons?: boolean;
  /** Optional default label when value is empty or custom preset (e.g. Signature studio) */
  extraBuiltinOptions?: Array<{ value: FontFamilyChoice; label: string; cssFamily?: string }>;
}

const BUILTIN_OPTIONS: Array<{ value: FontFamilyChoice; short: string; label: string }> = [
  { value: 'sans', short: 'Sans', label: 'Sans — Be Vietnam Pro' },
  { value: 'serif', short: 'Serif', label: 'Serif — Noto Serif' },
  { value: 'mono', short: 'Mono', label: 'Mono — JetBrains Mono' },
];

export const FontPicker: React.FC<FontPickerProps> = ({
  value,
  onChange,
  variant = 'panel',
  showBuiltinQuickButtons = true,
  extraBuiltinOptions,
}) => {
  const { lang } = useTranslation();
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const bridge = getPlatformBridge();

  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState('');
  const [scanning, setScanning] = useState(false);
  const [importing, setImporting] = useState(false);
  const [customFonts, setCustomFonts] = useState<CustomFontRecord[]>(() => getCustomFontRecords());
  const [systemFonts, setSystemFonts] = useState<SystemFontFamily[]>(() => getSystemFontFamilies());

  const containerRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    const sync = () => {
      setCustomFonts(getCustomFontRecords());
      setSystemFonts(getSystemFontFamilies());
    };
    const unsub = subscribeFontRegistry(sync);
    initFontRegistry().then(sync);
    return unsub;
  }, []);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (containerRef.current && !containerRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener('mousedown', onPointerDown);
    setTimeout(() => searchRef.current?.focus(), 20);
    return () => window.removeEventListener('mousedown', onPointerDown);
  }, [open]);

  const handleSelect = async (family: FontFamilyChoice) => {
    onChange(family);
    setOpen(false);
    setQuery('');
    await ensureFontLoadedForDisplay(family);
  };

  const handleImportFiles = async () => {
    setImporting(true);
    try {
      const added = await importCustomFontsFromDisk();
      if (added.length > 0) {
        const firstFamily = added[0].family;
        onChange(firstFamily);
        await ensureFontLoadedForDisplay(firstFamily);
        pushToast(
          lang === 'vi'
            ? `Đã thêm ${added.length} tệp font (${firstFamily}) vào MinPDF`
            : `Imported ${added.length} font file(s) (${firstFamily}) into MinPDF`,
          'emerald'
        );
      }
    } catch (err) {
      pushToast(
        err instanceof Error ? err.message : lang === 'vi' ? 'Không thể nhập font' : 'Font import failed',
        'rose'
      );
    } finally {
      setImporting(false);
    }
  };

  const handleRefreshSystem = async () => {
    setScanning(true);
    try {
      const found = await refreshSystemFonts();
      pushToast(
        lang === 'vi'
          ? `Đã quét thấy ${found.length} họ font chữ trên máy`
          : `Discovered ${found.length} font families on this device`,
        found.length > 0 ? 'cyan' : 'amber'
      );
    } finally {
      setScanning(false);
    }
  };

  const handleDeleteCustom = async (e: React.MouseEvent, rec: CustomFontRecord) => {
    e.stopPropagation();
    await removeCustomFont(rec.id);
    if (value.toLowerCase() === rec.family.toLowerCase()) {
      onChange('sans');
    }
    pushToast(
      lang === 'vi' ? `Đã gỡ font "${rec.family}"` : `Removed font "${rec.family}"`,
      'amber'
    );
  };

  const q = query.trim().toLowerCase();

  // Deduplicate custom font families for clean selection while keeping records for deletion
  const groupedCustomFonts = useMemo(() => {
    const map = new Map<string, CustomFontRecord[]>();
    for (const rec of customFonts) {
      if (q && !rec.family.toLowerCase().includes(q) && !rec.fileName.toLowerCase().includes(q)) {
        continue;
      }
      const key = rec.family.toLowerCase();
      const arr = map.get(key) || [];
      arr.push(rec);
      map.set(key, arr);
    }
    return Array.from(map.values());
  }, [customFonts, q]);

  const filteredSystemFonts = useMemo(() => {
    const list = q
      ? systemFonts.filter((f) => f.family.toLowerCase().includes(q))
      : systemFonts;
    // Cap rendered DOM rows at 160 unless user filters, keeping scroll buttery smooth
    return q ? list.slice(0, 200) : list.slice(0, 160);
  }, [q, systemFonts]);

  const filteredBuiltins = useMemo(() => {
    const items = [
      ...(extraBuiltinOptions || []).map((opt) => ({
        value: opt.value,
        label: opt.label,
        css: opt.cssFamily || resolveCssFontFamily(opt.value),
      })),
      ...BUILTIN_OPTIONS.map((b) => ({
        value: b.value,
        label: b.label,
        css: resolveCssFontFamily(b.value),
      })),
    ];
    if (!q) return items;
    return items.filter(
      (b) => b.label.toLowerCase().includes(q) || b.value.toLowerCase().includes(q)
    );
  }, [extraBuiltinOptions, q]);

  const activeLabel = useMemo(() => {
    const extra = extraBuiltinOptions?.find((o) => o.value === value);
    if (extra) return extra.label;
    return getDisplayFontLabel(value);
  }, [extraBuiltinOptions, value]);

  const canScanWebLocal = !bridge.isDesktop && supportsBrowserLocalFonts();

  return (
    <div
      ref={containerRef}
      className="relative"
      onPointerDown={(e) => {
        if (variant === 'compact') e.stopPropagation();
      }}
    >
      {/* Quick Built-in Trio (Panel Mode) */}
      {variant === 'panel' && showBuiltinQuickButtons && (
        <div className="glass-segmented rounded-xl w-full grid grid-cols-3 mb-2">
          {BUILTIN_OPTIONS.map((b) => (
            <button
              key={b.value}
              type="button"
              data-active={value === b.value}
              onClick={() => handleSelect(b.value)}
              style={{ fontFamily: resolveCssFontFamily(b.value) }}
              className="glass-ghost-btn h-7 rounded-lg text-xs"
            >
              {b.short}
            </button>
          ))}
        </div>
      )}

      {/* Main Trigger Row */}
      <div className={`flex items-center gap-1.5 ${variant === 'compact' ? '' : 'w-full'}`}>
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          title={activeLabel}
          className={
            variant === 'compact'
              ? 'flex items-center gap-1 bg-[var(--surface-input)] border border-[var(--border-strong)] hover:border-[var(--border-accent)] rounded-md px-1.5 py-0.5 text-[10px] text-[var(--chrome-platinum)] max-w-[125px]'
              : 'obsidian-input flex-1 flex items-center justify-between gap-2 rounded-xl px-2.5 h-8 text-xs hover:border-[var(--border-strong)] min-w-0'
          }
        >
          <span
            className="truncate text-left"
            style={{ fontFamily: resolveCssFontFamily(value) }}
          >
            {variant === 'compact'
              ? isBuiltinFontFamily(value)
                ? value.charAt(0).toUpperCase() + value.slice(1)
                : value
              : activeLabel}
          </span>
          <ChevronDown
            className={`shrink-0 text-[var(--chrome-secondary)] transition-transform ${
              variant === 'compact' ? 'w-2.5 h-2.5' : 'w-3.5 h-3.5'
            } ${open ? 'rotate-180 text-[var(--accent-primary)]' : ''}`}
          />
        </button>

        {variant === 'panel' && (
          <button
            type="button"
            disabled={importing}
            onClick={handleImportFiles}
            title={
              lang === 'vi'
                ? 'Nhập tệp font từ máy (.ttf / .otf)'
                : 'Import local font files (.ttf / .otf)'
            }
            className="glass-pill-btn h-8 px-2.5 rounded-xl text-[11px] shrink-0 text-[var(--accent-primary-soft)]"
          >
            <FolderPlus className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">{lang === 'vi' ? 'Thêm font' : 'Import'}</span>
          </button>
        )}
      </div>

      {/* Searchable Obsidian Glass Dropdown Menu */}
      {open && (
        <div
          className={`glass-modal rounded-2xl z-[80] overflow-hidden animate-glass-in ${
            variant === 'compact'
              ? 'absolute left-0 top-full mt-1.5 w-64'
              : 'absolute left-0 right-0 top-full mt-1.5 min-w-[230px]'
          }`}
        >
          {/* Search + Actions Header */}
          <div className="p-2 border-b border-[var(--border-hairline)] space-y-1.5 bg-[var(--surface-card)]">
            <div className="relative">
              <Search className="w-3.5 h-3.5 text-[var(--chrome-muted)] absolute left-2.5 top-1/2 -translate-y-1/2 pointer-events-none" />
              <input
                ref={searchRef}
                value={query}
                onChange={(e) => setQuery(e.target.value)}
                placeholder={
                  lang === 'vi' ? 'Tìm font chữ trên máy...' : 'Search fonts on device...'
                }
                className="obsidian-input w-full rounded-lg pl-7 pr-6 py-1 text-[11px] placeholder:text-[var(--chrome-muted)]"
              />
              {query && (
                <button
                  type="button"
                  onClick={() => setQuery('')}
                  className="absolute right-1.5 top-1/2 -translate-y-1/2 text-[var(--chrome-muted)] hover:text-[var(--chrome-platinum)]"
                >
                  <X className="w-3 h-3" />
                </button>
              )}
            </div>

            <div className="flex items-center gap-1">
              <button
                type="button"
                disabled={importing}
                onClick={handleImportFiles}
                className="glass-pill-btn flex-1 py-1 px-2 rounded-lg text-[10px] text-[var(--accent-primary-soft)]"
              >
                <FolderPlus className="w-3 h-3" />
                <span>
                  {importing
                    ? lang === 'vi'
                      ? 'Đang nhập...'
                      : 'Importing...'
                    : lang === 'vi'
                      ? 'Nhập tệp .TTF / .OTF'
                      : 'Import .TTF / .OTF'}
                </span>
              </button>

              {(bridge.isDesktop || canScanWebLocal) && (
                <button
                  type="button"
                  disabled={scanning}
                  onClick={handleRefreshSystem}
                  title={
                    lang === 'vi'
                      ? 'Quét lại danh sách font cài trên máy'
                      : 'Scan installed fonts on this machine'
                  }
                  className="glass-pill-btn py-1 px-2 rounded-lg text-[10px] text-[var(--chrome-secondary)]"
                >
                  <RefreshCw className={`w-3 h-3 ${scanning ? 'animate-spin text-[var(--accent-primary)]' : ''}`} />
                  {!bridge.isDesktop && (
                    <span>{lang === 'vi' ? 'Quét máy' : 'Scan PC'}</span>
                  )}
                </button>
              )}
            </div>
          </div>

          {/* Scrollable Font List */}
          <div className="max-h-64 overflow-y-auto p-1.5 space-y-2 bg-[var(--surface-elevated)]">
            {/* 1. Built-in Unicode Fonts */}
            {filteredBuiltins.length > 0 && (
              <div>
                <div className="px-2 py-0.5 text-[9px] uppercase tracking-wider text-[var(--chrome-muted)] flex items-center gap-1">
                  <Sparkles className="w-2.5 h-2.5 text-[var(--accent-primary)]" />
                  <span>{lang === 'vi' ? 'Font tích hợp sẵn' : 'Bundled Unicode Fonts'}</span>
                </div>
                <div className="space-y-0.5 mt-0.5">
                  {filteredBuiltins.map((item) => {
                    const active = value === item.value;
                    return (
                      <button
                        key={item.value}
                        type="button"
                        onClick={() => handleSelect(item.value)}
                        className={`w-full flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-left text-xs ${
                          active
                            ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)] font-medium'
                            : 'text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)]'
                        }`}
                      >
                        <span className="truncate" style={{ fontFamily: item.css }}>
                          {item.label}
                        </span>
                        {active && <Check className="w-3.5 h-3.5 shrink-0 text-[var(--accent-primary)]" />}
                      </button>
                    );
                  })}
                </div>
              </div>
            )}

            {/* 2. User-Imported Local Fonts (.ttf / .otf) */}
            {groupedCustomFonts.length > 0 && (
              <div>
                <div className="px-2 py-0.5 text-[9px] uppercase tracking-wider text-emerald-400/90 flex items-center gap-1">
                  <Type className="w-2.5 h-2.5" />
                  <span>
                    {lang === 'vi'
                      ? `Font đã nhập (${groupedCustomFonts.length})`
                      : `Imported Fonts (${groupedCustomFonts.length})`}
                  </span>
                </div>
                <div className="space-y-0.5 mt-0.5">
                  {groupedCustomFonts.map((recs) => {
                    const primary = recs[0];
                    const active = value.toLowerCase() === primary.family.toLowerCase();
                    return (
                      <div
                        key={primary.family.toLowerCase()}
                        onClick={() => handleSelect(primary.family)}
                        className={`group flex items-center justify-between gap-1.5 px-2 py-1.5 rounded-lg cursor-pointer text-xs ${
                          active
                            ? 'bg-emerald-500/15 text-emerald-500 font-medium'
                            : 'text-[var(--chrome-platinum)] hover:bg-[var(--surface-hover)]'
                        }`}
                      >
                        <div className="min-w-0 flex-1">
                          <div
                            className="truncate"
                            style={{ fontFamily: resolveCssFontFamily(primary.family) }}
                          >
                            {primary.family}
                          </div>
                          <div className="text-[9px] text-[#64748B] truncate">
                            {recs.map((r) => r.style).join(', ')}
                          </div>
                        </div>
                        <div className="flex items-center gap-1 shrink-0">
                          {active && <Check className="w-3.5 h-3.5 text-emerald-400" />}
                          <button
                            type="button"
                            onClick={(e) => handleDeleteCustom(e, primary)}
                            title={lang === 'vi' ? 'Gỡ font này' : 'Remove font'}
                            className="opacity-0 group-hover:opacity-100 p-1 rounded hover:bg-rose-500/20 text-rose-400 transition"
                          >
                            <Trash2 className="w-3 h-3" />
                          </button>
                        </div>
                      </div>
                    );
                  })}
                </div>
              </div>
            )}

            {/* 3. Installed PC System Fonts */}
            <div>
              <div className="px-2 py-0.5 text-[9px] uppercase tracking-wider text-[#94A3B8] flex items-center justify-between">
                <span className="flex items-center gap-1">
                  <HardDrive className="w-2.5 h-2.5 text-[var(--accent-secondary)]" />
                  <span>
                    {lang === 'vi'
                      ? `Font trên máy tính (${systemFonts.length})`
                      : `System Fonts (${systemFonts.length})`}
                  </span>
                </span>
              </div>

              {filteredSystemFonts.length === 0 ? (
                <div className="px-2 py-2.5 text-[10px] text-[#64748B] leading-relaxed">
                  {systemFonts.length === 0
                    ? canScanWebLocal
                      ? lang === 'vi'
                        ? 'Bấm "Quét máy" ở trên để đọc font cài trên máy hoặc bấm "Nhập tệp .TTF / .OTF".'
                        : 'Click "Scan PC" above to list local fonts, or import .TTF / .OTF files.'
                      : lang === 'vi'
                        ? 'Bấm "Nhập tệp .TTF / .OTF" ở trên để thêm bất kỳ font chữ nào từ máy của bạn.'
                        : 'Click "Import .TTF / .OTF" above to add any font files from your computer.'
                    : lang === 'vi'
                      ? `Không tìm thấy font khớp "${query}".`
                      : `No fonts match "${query}".`}
                </div>
              ) : (
                <div className="space-y-0.5 mt-0.5">
                  {filteredSystemFonts.map((sf) => {
                    const active = value.toLowerCase() === sf.family.toLowerCase();
                    return (
                      <button
                        key={sf.family}
                        type="button"
                        onClick={() => handleSelect(sf.family)}
                        className={`w-full flex items-center justify-between gap-2 px-2 py-1.5 rounded-lg text-left text-xs ${
                          active
                            ? 'bg-[var(--accent-primary-bg)] text-[var(--accent-primary)] font-medium'
                            : 'text-[var(--chrome-secondary)] hover:bg-[var(--surface-hover)] hover:text-[var(--chrome-platinum)]'
                        }`}
                      >
                        <span
                          className="truncate"
                          style={{ fontFamily: resolveCssFontFamily(sf.family) }}
                        >
                          {sf.family}
                        </span>
                        <span className="flex items-center gap-1 shrink-0">
                          {sf.boldPath && (
                            <span className="text-[8px] px-1 rounded bg-[var(--surface-subtle)] text-[var(--chrome-secondary)] font-bold">
                              B
                            </span>
                          )}
                          {sf.italicPath && (
                            <span className="text-[8px] px-1 rounded bg-[var(--surface-subtle)] text-[var(--chrome-secondary)] italic">
                              I
                            </span>
                          )}
                          {active && <Check className="w-3.5 h-3.5 text-[var(--accent-primary)]" />}
                        </span>
                      </button>
                    );
                  })}
                  {!q && systemFonts.length > 160 && (
                    <div className="px-2 py-1 text-[9px] text-center text-[#64748B]">
                      {lang === 'vi'
                        ? `Đang hiển thị 160 / ${systemFonts.length} font — gõ vào ô tìm kiếm để lọc nhanh.`
                        : `Showing 160 of ${systemFonts.length} fonts — type above to search all.`}
                    </div>
                  )}
                </div>
              )}
            </div>
          </div>
        </div>
      )}
    </div>
  );
};
