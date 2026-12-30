import React from 'react';
import { ImagePlus, Layers, SlidersHorizontal, Type } from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { ModalHeader, ObsidianSlider, ObsidianSwitch } from '@/components/common/StudioControls';
import { GlassModalShell } from '@/components/common/GlassModalShell';

export const LayoutToolsModal: React.FC = () => {
  const { t, lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const setWatermark = useWorkspaceStore((s) => s.setWatermark);
  const setHeaderFooter = useWorkspaceStore((s) => s.setHeaderFooter);
  const pushUndoCheckpoint = useWorkspaceStore((s) => s.pushUndoCheckpoint);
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
    <GlassModalShell
      open={activeModal === 'layout'}
      onClose={() => setActiveModal(null)}
      ariaLabel={t.organizer.watermarkHeader}
      maxWidthClass="max-w-3xl"
      containerClassName="max-h-[85vh] rounded-[26px] flex flex-col"
    >
        <ModalHeader
          icon={<SlidersHorizontal className="w-4 h-4 text-[var(--accent-primary)]" />}
          title={t.organizer.watermarkHeader}
          subtitle={lang === 'vi' ? 'Hình mờ, Đầu trang, Chân trang & Đánh số Bates' : 'Watermark, Header, Footer & Bates Numbering'}
          onClose={() => setActiveModal(null)}
        />

        <div className="flex-1 overflow-y-auto p-5 space-y-5">
          {/* Watermark Section (Text OR Image + Over/Under Layer) */}
          <section className="rounded-2xl bg-white/[0.025] border border-white/[0.06] p-5 space-y-4">
            <div className="flex items-center justify-between gap-4">
              <h3 className="text-xs font-semibold uppercase tracking-[0.12em] text-[var(--accent-primary)]">
                {t.organizer.watermarkTitle}
              </h3>
              <div className="w-auto">
                <ObsidianSwitch
                  label={t.organizer.enableWatermark}
                  checked={wm.enabled}
                  onChange={(checked) => setWatermark({ enabled: checked })}
                />
              </div>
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
                  <ImagePlus className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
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
                    onFocus={() => pushUndoCheckpoint()}
                    onChange={(e) => setWatermark({ text: e.target.value }, false)}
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
                    <ImagePlus className="w-4 h-4 text-[var(--accent-primary)] shrink-0" />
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
                  onFocus={() => pushUndoCheckpoint()}
                  onChange={(e) => setWatermark({ pageRange: e.target.value }, false)}
                  placeholder={lang === 'vi' ? 'Tất cả trang' : 'All pages'}
                  className="glass-well w-full rounded-xl px-3 py-2 text-xs text-[#E2E8F0] focus:outline-none"
                />
              </div>
            </div>

            <div className="grid grid-cols-2 md:grid-cols-4 gap-3.5 items-center">
              {wm.mode === 'text' ? (
                <div>
                  <label className="text-[11px] text-[#94A3B8] block mb-1.5">{t.props.strokeColor}</label>
                  <input
                    type="color"
                    value={wm.color}
                    onPointerDown={() => pushUndoCheckpoint()}
                    onChange={(e) => setWatermark({ color: e.target.value }, false)}
                    className="w-full h-8 rounded-lg bg-transparent cursor-pointer"
                  />
                </div>
              ) : (
                <div onPointerDown={() => pushUndoCheckpoint()}>
                  <ObsidianSlider
                    label={lang === 'vi' ? 'Kích thước ảnh' : 'Image Scale'}
                    valueLabel={`${Math.round((wm.imageScale ?? 0.42) * 100)}%`}
                    min={0.12}
                    max={0.9}
                    step={0.04}
                    value={wm.imageScale ?? 0.42}
                    onChange={(v) => setWatermark({ imageScale: v }, false)}
                  />
                </div>
              )}
              <div onPointerDown={() => pushUndoCheckpoint()}>
                <ObsidianSlider
                  label={t.props.opacity}
                  valueLabel={`${Math.round(wm.opacity * 100)}%`}
                  min={0.05}
                  max={0.75}
                  step={0.05}
                  value={wm.opacity}
                  onChange={(v) => setWatermark({ opacity: v }, false)}
                />
              </div>
              {wm.mode === 'text' && (
                <div onPointerDown={() => pushUndoCheckpoint()}>
                  <ObsidianSlider
                    label={t.props.fontSize}
                    valueLabel={`${wm.fontSize}pt`}
                    min={16}
                    max={96}
                    value={wm.fontSize}
                    onChange={(v) => setWatermark({ fontSize: v }, false)}
                  />
                </div>
              )}
              <div onPointerDown={() => pushUndoCheckpoint()}>
                <ObsidianSlider
                  label={t.organizer.rotationAngle}
                  valueLabel={`${wm.rotation}°`}
                  min={-90}
                  max={90}
                  value={wm.rotation}
                  onChange={(v) => setWatermark({ rotation: v }, false)}
                />
              </div>
            </div>

            <div className="max-w-xs">
              <ObsidianSwitch
                label={t.organizer.tiledMode}
                checked={wm.tiled}
                onChange={(checked) => setWatermark({ tiled: checked })}
              />
            </div>
          </section>

          {/* Header / Footer / Bates Section */}
          <section className="rounded-2xl bg-white/[0.025] border border-white/[0.06] p-5 space-y-4">
            <div className="flex items-center justify-between gap-4">
              <h3 className="text-xs font-semibold uppercase tracking-[0.12em] text-[var(--accent-secondary)]">
                {t.organizer.headerFooterTitle}
              </h3>
              <div className="w-auto">
                <ObsidianSwitch
                  label={t.organizer.enableHeaderFooter}
                  checked={hf.enabled}
                  onChange={(checked) => setHeaderFooter({ enabled: checked })}
                />
              </div>
            </div>

            <p className="text-[11px] text-[#94A3B8]">
              {lang === 'vi' ? 'Biến hỗ trợ' : 'Variables'}:{' '}
              <code className="text-[var(--accent-primary)]">{'{page}'}</code>,{' '}
              <code className="text-[var(--accent-primary)]">{'{total}'}</code>,{' '}
              <code className="text-[var(--accent-primary)]">{'{date}'}</code>,{' '}
              <code className="text-[var(--accent-primary)]">{'{bates}'}</code>
            </p>

            <div className="grid grid-cols-3 gap-2.5">
              <input
                value={hf.headerLeft}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => setHeaderFooter({ headerLeft: e.target.value }, false)}
                placeholder={lang === 'vi' ? 'Đầu trang trái' : 'Header Left'}
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.headerCenter}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => setHeaderFooter({ headerCenter: e.target.value }, false)}
                placeholder={lang === 'vi' ? 'Đầu trang giữa' : 'Header Center'}
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.headerRight}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => setHeaderFooter({ headerRight: e.target.value }, false)}
                placeholder={lang === 'vi' ? 'Đầu trang phải' : 'Header Right'}
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.footerLeft}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => setHeaderFooter({ footerLeft: e.target.value }, false)}
                placeholder={lang === 'vi' ? 'Chân trang trái ({bates})' : 'Footer Left ({bates})'}
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.footerCenter}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => setHeaderFooter({ footerCenter: e.target.value }, false)}
                placeholder={lang === 'vi' ? 'Chân trang giữa' : 'Footer Center'}
                className="glass-well rounded-xl px-2.5 py-2 text-xs text-[#E2E8F0] focus:outline-none"
              />
              <input
                value={hf.footerRight}
                onFocus={() => pushUndoCheckpoint()}
                onChange={(e) => setHeaderFooter({ footerRight: e.target.value }, false)}
                placeholder={lang === 'vi' ? 'Chân trang phải' : 'Footer Right'}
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
    </GlassModalShell>
  );
};
