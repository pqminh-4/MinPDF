import React from 'react';
import { ImagePlus, Layers, SlidersHorizontal, Type, X } from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';

export const LayoutToolsModal: React.FC = () => {
  const { t, lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const setWatermark = useWorkspaceStore((s) => s.setWatermark);
  const setHeaderFooter = useWorkspaceStore((s) => s.setHeaderFooter);
  const activeTab = useActiveTab();

  if (activeModal !== 'layout' || !activeTab) return null;

  const wm = activeTab.edits.watermark;
  const hf = activeTab.edits.headerFooter;

  const handleWatermarkImagePick = (e: React.ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    if (!file) return;
    const reader = new FileReader();
    reader.onload = () => {
      setWatermark({
        mode: 'image',
        enabled: true,
        imageDataUrl: String(reader.result || ''),
      });
    };
    reader.readAsDataURL(file);
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-[#05070D]/80 backdrop-blur-md flex items-center justify-center p-6"
      onClick={() => setActiveModal(null)}
    >
      <div
        className="glass-modal w-full max-w-3xl max-h-[85vh] rounded-3xl flex flex-col overflow-hidden animate-glass-in"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-6 py-4 border-b border-white/10 flex items-center justify-between">
          <div className="flex items-center gap-3">
            <SlidersHorizontal className="w-5 h-5 text-[#22D3EE]" />
            <h2 className="text-base font-bold text-[#E2E8F0]">{t.organizer.watermarkHeader}</h2>
          </div>
          <button
            onClick={() => setActiveModal(null)}
            className="glass-pill-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-6 space-y-6">
          {/* Watermark Section (Text OR Image + Over/Under Layer) */}
          <section className="glass-well rounded-2xl p-5 space-y-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-[#22D3EE]">{t.organizer.watermarkTitle}</h3>
              <label className="flex items-center gap-2 text-xs text-[#E2E8F0] cursor-pointer">
                <input
                  type="checkbox"
                  checked={wm.enabled}
                  onChange={(e) => setWatermark({ enabled: e.target.checked })}
                  className="accent-[#22D3EE]"
                />
                <span>{t.organizer.enableWatermark}</span>
              </label>
            </div>

            {/* Mode (Text vs Image) & Layer (Over vs Under) */}
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-1.5">
                <button
                  data-active={wm.mode === 'text'}
                  onClick={() => setWatermark({ mode: 'text' })}
                  className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
                >
                  <Type className="w-3.5 h-3.5" />
                  <span>{lang === 'vi' ? 'Watermark Chữ' : 'Text Watermark'}</span>
                </button>
                <button
                  data-active={wm.mode === 'image'}
                  onClick={() => setWatermark({ mode: 'image' })}
                  className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
                >
                  <ImagePlus className="w-3.5 h-3.5 text-[#22D3EE]" />
                  <span>{lang === 'vi' ? 'Watermark Ảnh / Logo' : 'Image / Logo'}</span>
                </button>
              </div>

              <div className="flex items-center gap-1.5">
                <Layers className="w-3.5 h-3.5 text-[#94A3B8]" />
                <button
                  data-active={wm.layer === 'over'}
                  onClick={() => setWatermark({ layer: 'over' })}
                  className="glass-pill-btn px-2.5 py-1 rounded-xl text-[11px]"
                >
                  {lang === 'vi' ? 'Đè lên trên' : 'Over content'}
                </button>
                <button
                  data-active={wm.layer === 'under'}
                  onClick={() => setWatermark({ layer: 'under' })}
                  className="glass-pill-btn px-2.5 py-1 rounded-xl text-[11px]"
                >
                  {lang === 'vi' ? 'Chìm dưới chữ' : 'Under content'}
                </button>
              </div>
            </div>

            <div className="grid grid-cols-1 md:grid-cols-2 gap-3">
              {wm.mode === 'text' ? (
                <div>
                  <label className="text-xs text-[#94A3B8] block mb-1">
                    {t.organizer.watermarkText}
                  </label>
                  <input
                    value={wm.text}
                    onChange={(e) => setWatermark({ text: e.target.value })}
                    className="glass-well w-full rounded-xl px-3 py-2 text-xs text-[#E2E8F0] focus:outline-none"
                  />
                </div>
              ) : (
                <div>
                  <label className="text-xs text-[#94A3B8] block mb-1">
                    {lang === 'vi' ? 'Ảnh Logo Watermark (PNG/JPG)' : 'Logo Image (PNG/JPG)'}
                  </label>
                  <label className="glass-pill-btn w-full py-2 px-3 rounded-xl text-xs cursor-pointer justify-between">
                    <span className="truncate">
                      {wm.imageDataUrl
                        ? lang === 'vi'
                          ? 'Đã tải ảnh Watermark ✓'
                          : 'Watermark image loaded ✓'
                        : lang === 'vi'
                        ? 'Chọn ảnh Logo...'
                        : 'Select Logo Image...'}
                    </span>
                    <ImagePlus className="w-4 h-4 text-[#22D3EE] shrink-0" />
                    <input
                      type="file"
                      accept="image/png,image/jpeg,image/webp"
                      className="hidden"
                      onChange={handleWatermarkImagePick}
                    />
                  </label>
                </div>
              )}

              <div>
                <label className="text-xs text-[#94A3B8] block mb-1">
                  {lang === 'vi'
                    ? 'Phạm vi trang (trống = tất cả, VD: 1-3, 5)'
                    : 'Page Range (blank = all, e.g. 1-3, 5)'}
                </label>
                <input
                  value={wm.pageRange}
                  onChange={(e) => setWatermark({ pageRange: e.target.value })}
                  placeholder="All pages"
                  className="glass-well w-full rounded-xl px-3 py-2 text-xs text-[#E2E8F0] focus:outline-none"
                />
              </div>
            </div>

            <div className="grid grid-cols-2 md:grid-cols-4 gap-3 items-center">
              {wm.mode === 'text' ? (
                <div>
                  <label className="text-xs text-[#94A3B8] block mb-1">{t.props.strokeColor}</label>
                  <input
                    type="color"
                    value={wm.color}
                    onChange={(e) => setWatermark({ color: e.target.value })}
                    className="w-full h-8 rounded-lg bg-transparent cursor-pointer"
                  />
                </div>
              ) : (
                <div>
                  <label className="text-xs text-[#94A3B8] block mb-1">
                    {lang === 'vi' ? 'Kích thước ảnh' : 'Image Scale'} (
                    {Math.round((wm.imageScale ?? 0.42) * 100)}%)
                  </label>
                  <input
                    type="range"
                    min={0.12}
                    max={0.9}
                    step={0.04}
                    value={wm.imageScale ?? 0.42}
                    onChange={(e) => setWatermark({ imageScale: Number(e.target.value) })}
                    className="w-full accent-[#22D3EE]"
                  />
                </div>
              )}
              <div>
                <label className="text-xs text-[#94A3B8] block mb-1">
                  {t.props.opacity} ({Math.round(wm.opacity * 100)}%)
                </label>
                <input
                  type="range"
                  min={0.05}
                  max={0.75}
                  step={0.05}
                  value={wm.opacity}
                  onChange={(e) => setWatermark({ opacity: Number(e.target.value) })}
                  className="w-full accent-[#22D3EE]"
                />
              </div>
              {wm.mode === 'text' && (
                <div>
                  <label className="text-xs text-[#94A3B8] block mb-1">
                    {t.props.fontSize} ({wm.fontSize}pt)
                  </label>
                  <input
                    type="range"
                    min={16}
                    max={96}
                    value={wm.fontSize}
                    onChange={(e) => setWatermark({ fontSize: Number(e.target.value) })}
                    className="w-full accent-[#22D3EE]"
                  />
                </div>
              )}
              <div>
                <label className="text-xs text-[#94A3B8] block mb-1">
                  {t.organizer.rotationAngle} ({wm.rotation}°)
                </label>
                <input
                  type="range"
                  min={-90}
                  max={90}
                  value={wm.rotation}
                  onChange={(e) => setWatermark({ rotation: Number(e.target.value) })}
                  className="w-full accent-[#22D3EE]"
                />
              </div>
            </div>

            <label className="flex items-center gap-2 text-xs text-[#CBD5E1] cursor-pointer">
              <input
                type="checkbox"
                checked={wm.tiled}
                onChange={(e) => setWatermark({ tiled: e.target.checked })}
                className="accent-[#22D3EE]"
              />
              <span>{t.organizer.tiledMode}</span>
            </label>
          </section>

          {/* Header / Footer / Bates Section */}
          <section className="glass-well rounded-2xl p-5 space-y-4">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-[#3B82F6]">
                {t.organizer.headerFooterTitle}
              </h3>
              <label className="flex items-center gap-2 text-xs text-[#E2E8F0] cursor-pointer">
                <input
                  type="checkbox"
                  checked={hf.enabled}
                  onChange={(e) => setHeaderFooter({ enabled: e.target.checked })}
                  className="accent-[#22D3EE]"
                />
                <span>{t.organizer.enableHeaderFooter}</span>
              </label>
            </div>

            <p className="text-[11px] text-[#94A3B8]">
              {lang === 'vi' ? 'Biến hỗ trợ' : 'Variables'}:{' '}
              <code className="text-[#22D3EE]">{'{page}'}</code>,{' '}
              <code className="text-[#22D3EE]">{'{total}'}</code>,{' '}
              <code className="text-[#22D3EE]">{'{date}'}</code>,{' '}
              <code className="text-[#22D3EE]">{'{bates}'}</code>
            </p>

            <div className="grid grid-cols-3 gap-2.5">
              <input
                value={hf.headerLeft}
                onChange={(e) => setHeaderFooter({ headerLeft: e.target.value })}
                placeholder="Header Left"
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.headerCenter}
                onChange={(e) => setHeaderFooter({ headerCenter: e.target.value })}
                placeholder="Header Center"
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.headerRight}
                onChange={(e) => setHeaderFooter({ headerRight: e.target.value })}
                placeholder="Header Right"
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.footerLeft}
                onChange={(e) => setHeaderFooter({ footerLeft: e.target.value })}
                placeholder="Footer Left ({bates})"
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.footerCenter}
                onChange={(e) => setHeaderFooter({ footerCenter: e.target.value })}
                placeholder="Footer Center"
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.footerRight}
                onChange={(e) => setHeaderFooter({ footerRight: e.target.value })}
                placeholder="Footer Right"
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
            </div>

            <div className="grid grid-cols-2 md:grid-cols-6 gap-3">
              <div>
                <label className="text-[11px] text-[#94A3B8] block mb-1">
                  {t.organizer.batesPrefix}
                </label>
                <input
                  value={hf.batesPrefix}
                  onChange={(e) => setHeaderFooter({ batesPrefix: e.target.value })}
                  className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs font-mono text-[#E2E8F0]"
                />
              </div>
              <div>
                <label className="text-[11px] text-[#94A3B8] block mb-1">
                  {t.organizer.batesStart}
                </label>
                <input
                  type="number"
                  min={1}
                  value={hf.batesStart}
                  onChange={(e) => setHeaderFooter({ batesStart: Number(e.target.value) || 1 })}
                  className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs font-mono text-[#E2E8F0]"
                />
              </div>
              <div>
                <label className="text-[11px] text-[#94A3B8] block mb-1">
                  {lang === 'vi' ? 'Số chữ số' : 'Digits'}
                </label>
                <input
                  type="number"
                  min={2}
                  max={8}
                  value={hf.batesDigits}
                  onChange={(e) =>
                    setHeaderFooter({ batesDigits: Math.max(2, Math.min(8, Number(e.target.value) || 4)) })
                  }
                  className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs font-mono text-[#E2E8F0]"
                />
              </div>
              <div>
                <label className="text-[11px] text-[#94A3B8] block mb-1">{t.props.fontSize}</label>
                <input
                  type="number"
                  min={7}
                  max={24}
                  value={hf.fontSize}
                  onChange={(e) => setHeaderFooter({ fontSize: Number(e.target.value) || 10 })}
                  className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs font-mono text-[#E2E8F0]"
                />
              </div>
              <div>
                <label className="text-[11px] text-[#94A3B8] block mb-1">
                  {lang === 'vi' ? 'Lề (pt)' : 'Margin (pt)'}
                </label>
                <input
                  type="number"
                  min={10}
                  max={96}
                  value={hf.marginPt}
                  onChange={(e) =>
                    setHeaderFooter({ marginPt: Math.max(10, Math.min(96, Number(e.target.value) || 28)) })
                  }
                  className="glass-well w-full rounded-xl px-2.5 py-1.5 text-xs font-mono text-[#E2E8F0]"
                />
              </div>
              <div>
                <label className="text-[11px] text-[#94A3B8] block mb-1">
                  {lang === 'vi' ? 'Màu chữ' : 'Color'}
                </label>
                <input
                  type="color"
                  value={hf.color}
                  onChange={(e) => setHeaderFooter({ color: e.target.value })}
                  className="w-full h-8 rounded-lg bg-transparent cursor-pointer"
                />
              </div>
            </div>
          </section>
        </div>

        <div className="px-6 py-3.5 border-t border-white/10 flex justify-end">
          <button
            onClick={() => setActiveModal(null)}
            className="glass-cta-btn px-5 py-2 rounded-2xl text-xs"
          >
            {t.app.apply}
          </button>
        </div>
      </div>
    </div>
  );
};
