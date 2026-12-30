import React, { useEffect, useMemo, useRef, useState } from 'react';
import { Keyboard, Search, X } from 'lucide-react';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { ModalHeader } from '@/components/common/StudioControls';
import { GlassModalShell } from '@/components/common/GlassModalShell';
import {
  filterShortcuts,
  SHORTCUT_CATEGORIES,
  type ShortcutCategory,
  type ShortcutDefinition,
} from '@/services/shortcuts/shortcutRegistry';

export const ShortcutsModal: React.FC = () => {
  const { lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);

  const [query, setQuery] = useState('');
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (activeModal === 'shortcuts') {
      setQuery('');
      const timer = window.setTimeout(() => searchRef.current?.focus(), 30);
      return () => window.clearTimeout(timer);
    }
  }, [activeModal]);

  const grouped = useMemo(() => {
    const matched = filterShortcuts(query, lang);
    const map = new Map<ShortcutCategory, ShortcutDefinition[]>();
    for (const item of matched) {
      const list = map.get(item.category) || [];
      list.push(item);
      map.set(item.category, list);
    }
    return SHORTCUT_CATEGORIES.map((cat) => ({
      ...cat,
      items: map.get(cat.id) || [],
    })).filter((g) => g.items.length > 0);
  }, [lang, query]);

  if (activeModal !== 'shortcuts') return null;

  return (
    <GlassModalShell
      open={activeModal === 'shortcuts'}
      onClose={() => setActiveModal(null)}
      ariaLabel={lang === 'vi' ? 'Bảng Phím Tắt MinPDF Studio' : 'MinPDF Studio Keyboard Shortcuts'}
      maxWidthClass="max-w-4xl"
      containerClassName="max-h-[84vh] rounded-[26px] flex flex-col"
    >
        <ModalHeader
          icon={<Keyboard className="w-4 h-4 text-[var(--accent-primary)]" />}
          title={lang === 'vi' ? 'Bảng Phím Tắt MinPDF Studio' : 'MinPDF Studio Keyboard Shortcuts'}
          subtitle={
            lang === 'vi'
              ? 'Nhấn Ctrl+/ hoặc ? bất cứ lúc nào để mở bảng tra cứu nhanh'
              : 'Press Ctrl+/ or ? anytime to open this cheat sheet'
          }
          onClose={() => setActiveModal(null)}
          rightSlot={
            <kbd className="hidden sm:inline-flex text-[10px] font-mono px-2 py-1 rounded-md bg-white/[0.05] border border-white/[0.08] text-[#94A3B8]">
              ESC
            </kbd>
          }
        />

        {/* Live Search Filter */}
        <div className="px-5 pt-4 pb-2 shrink-0">
          <div className="obsidian-input rounded-xl px-3 py-2 flex items-center gap-2.5">
            <Search className="w-3.5 h-3.5 text-[#64748B] shrink-0" />
            <input
              ref={searchRef}
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder={
                lang === 'vi'
                  ? 'Tìm phím tắt theo tên tác vụ hoặc phím (VD: highlight, xoay, Ctrl+S)...'
                  : 'Filter shortcuts by action or key (e.g. highlight, rotate, Ctrl+S)...'
              }
              className="w-full bg-transparent text-xs text-[#F8FAFC] placeholder:text-[#64748B] focus:outline-none"
            />
            {query && (
              <button
                type="button"
                onClick={() => setQuery('')}
                className="text-[#64748B] hover:text-[#F1F5F9] transition"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        </div>

        {/* Categorized 2-Column Shortcut Grid */}
        <div className="flex-1 overflow-y-auto px-5 py-3">
          {grouped.length === 0 ? (
            <div className="py-16 text-center text-xs text-[#64748B]">
              {lang === 'vi' ? 'Không tìm thấy phím tắt phù hợp.' : 'No matching shortcuts found.'}
            </div>
          ) : (
            <div className="grid grid-cols-1 md:grid-cols-2 gap-4 pb-2">
              {grouped.map((group) => (
                <section
                  key={group.id}
                  className="rounded-2xl bg-white/[0.025] border border-white/[0.06] p-4 space-y-2.5"
                >
                  <div className="flex items-center justify-between pb-1.5 border-b border-white/[0.06]">
                    <h3 className="text-[11px] font-semibold uppercase tracking-[0.12em] text-[#CBD5E1]">
                      {lang === 'vi' ? group.labelVi : group.labelEn}
                    </h3>
                    <span className="text-[10px] font-mono tabular-nums text-[#64748B]">
                      {group.items.length}
                    </span>
                  </div>

                  <div className="space-y-1.5">
                    {group.items.map((sc) => (
                      <div
                        key={sc.id}
                        className="flex items-center justify-between gap-3 py-1 text-xs"
                      >
                        <span className="text-[#CBD5E1] leading-snug">
                          {lang === 'vi' ? sc.labelVi : sc.labelEn}
                        </span>
                        <div className="flex items-center gap-1 shrink-0">
                          {sc.keys.map((keycap, idx) => (
                            <React.Fragment key={`${sc.id}_${keycap}_${idx}`}>
                              {idx > 0 && (
                                <span className="text-[10px] text-[#64748B] font-mono">+</span>
                              )}
                              <kbd className="min-w-[22px] text-center px-1.5 py-0.5 rounded-md bg-white/[0.06] border border-white/[0.11] shadow-[inset_0_1px_0_rgba(255,255,255,0.14)] text-[10.5px] font-mono text-[#F8FAFC]">
                                {keycap}
                              </kbd>
                            </React.Fragment>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                </section>
              ))}
            </div>
          )}
        </div>

        {/* Footer Tip */}
        <div className="px-5 py-3 border-t border-white/[0.06] bg-white/[0.015] flex flex-wrap items-center justify-between gap-2 text-[11px] text-[#64748B] shrink-0">
          <span>
            {lang === 'vi'
              ? 'Phím đơn (V, H, M, P, T, X...) tự động tạm dừng khi bạn đang gõ chữ hoặc mở hộp thoại.'
              : 'Single-key shortcuts (V, H, M, P, T, X...) automatically pause while typing or inside modals.'}
          </span>
          <span className="font-mono text-[#94A3B8]">MinPDF Studio</span>
        </div>
    </GlassModalShell>
  );
};
