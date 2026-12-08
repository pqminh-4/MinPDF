import React, { useState } from 'react';
import { ChevronDown, X } from 'lucide-react';

interface ObsidianSliderProps {
  label?: string;
  valueLabel?: string;
  min: number;
  max: number;
  step?: number;
  value: number;
  onChange: (value: number) => void;
  onPointerDown?: () => void;
  disabled?: boolean;
  className?: string;
}

export const ObsidianSlider: React.FC<ObsidianSliderProps> = ({
  label,
  valueLabel,
  min,
  max,
  step = 1,
  value,
  onChange,
  onPointerDown,
  disabled = false,
  className = '',
}) => {
  const span = Math.max(max - min, 0.0001);
  const pct = Math.max(0, Math.min(100, ((value - min) / span) * 100));

  return (
    <div className={`space-y-1.5 ${className}`}>
      {(label || valueLabel) && (
        <div className="flex items-center justify-between text-[11px]">
          {label && <span className="text-[#94A3B8]">{label}</span>}
          {valueLabel && (
            <span className="font-mono tabular-nums text-[#E2E8F0]">{valueLabel}</span>
          )}
        </div>
      )}
      <input
        type="range"
        min={min}
        max={max}
        step={step}
        value={value}
        disabled={disabled}
        onPointerDown={onPointerDown}
        onChange={(e) => onChange(Number(e.target.value))}
        style={{ '--slider-pct': `${pct}%` } as React.CSSProperties}
        className="obsidian-slider"
      />
    </div>
  );
};

interface ObsidianSwitchProps {
  checked: boolean;
  onChange: (checked: boolean) => void;
  label?: React.ReactNode;
  description?: string;
  disabled?: boolean;
  className?: string;
}

export const ObsidianSwitch: React.FC<ObsidianSwitchProps> = ({
  checked,
  onChange,
  label,
  description,
  disabled = false,
  className = '',
}) => {
  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      disabled={disabled}
      onClick={() => onChange(!checked)}
      className={`group flex items-center justify-between gap-3 w-full text-left disabled:opacity-40 ${className}`}
    >
      {(label || description) && (
        <div className="min-w-0 flex-1">
          {label && (
            <div className="text-xs text-[#CBD5E1] group-hover:text-[#F8FAFC] transition leading-snug">
              {label}
            </div>
          )}
          {description && (
            <div className="text-[11px] text-[#64748B] leading-snug mt-0.5">{description}</div>
          )}
        </div>
      )}
      <span
        className={`relative inline-flex h-[18px] w-8 shrink-0 items-center rounded-full border transition-all duration-200 ${
          checked
            ? 'bg-gradient-to-r from-[#22D3EE]/80 to-[#3B82F6]/85 border-[#22D3EE]/60 shadow-[0_0_12px_-3px_rgba(34,211,238,0.55)]'
            : 'bg-white/[0.06] border-white/10 group-hover:border-white/20'
        }`}
      >
        <span
          className={`inline-block h-3 w-3 rounded-full bg-[#F8FAFC] shadow-sm transition-transform duration-200 ${
            checked ? 'translate-x-[15px]' : 'translate-x-[2px]'
          }`}
        />
      </span>
    </button>
  );
};

interface InspectorSectionProps {
  title: string;
  badge?: string | number;
  defaultOpen?: boolean;
  rightSlot?: React.ReactNode;
  children: React.ReactNode;
  className?: string;
}

export const InspectorSection: React.FC<InspectorSectionProps> = ({
  title,
  badge,
  defaultOpen = true,
  rightSlot,
  children,
  className = '',
}) => {
  const [open, setOpen] = useState(defaultOpen);

  return (
    <div className={`rounded-2xl bg-white/[0.025] border border-white/[0.06] ${className}`}>
      <div className="flex items-center justify-between px-3 py-2.5 gap-2">
        <button
          type="button"
          onClick={() => setOpen((v) => !v)}
          className="flex items-center gap-1.5 min-w-0 flex-1 text-left group"
        >
          <ChevronDown
            className={`w-3.5 h-3.5 text-[#64748B] group-hover:text-[#CBD5E1] transition-transform duration-200 shrink-0 ${
              open ? '' : '-rotate-90'
            }`}
          />
          <span className="text-[11px] font-semibold uppercase tracking-[0.11em] text-[#94A3B8] group-hover:text-[#F1F5F9] truncate transition">
            {title}
          </span>
          {badge !== undefined && (
            <span className="px-1.5 py-0.5 rounded-full bg-white/[0.06] text-[10px] font-mono tabular-nums text-[#CBD5E1]">
              {badge}
            </span>
          )}
        </button>
        {rightSlot}
      </div>
      {open && <div className="px-3 pb-3 pt-0.5 space-y-3">{children}</div>}
    </div>
  );
};

interface ModalHeaderProps {
  icon: React.ReactNode;
  title: string;
  subtitle?: string;
  onClose: () => void;
  rightSlot?: React.ReactNode;
}

export const ModalHeader: React.FC<ModalHeaderProps> = ({
  icon,
  title,
  subtitle,
  onClose,
  rightSlot,
}) => {
  return (
    <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between gap-3 shrink-0">
      <div className="flex items-center gap-3 min-w-0">
        <div className="w-9 h-9 rounded-xl bg-white/[0.045] border border-white/[0.09] flex items-center justify-center shrink-0 shadow-[inset_0_1px_0_rgba(255,255,255,0.12)]">
          {icon}
        </div>
        <div className="min-w-0">
          <h2 className="text-sm font-semibold text-[#F8FAFC] truncate leading-tight">{title}</h2>
          {subtitle && (
            <p className="text-[11px] text-[#94A3B8] truncate mt-0.5 leading-snug">{subtitle}</p>
          )}
        </div>
      </div>
      <div className="flex items-center gap-1.5 shrink-0">
        {rightSlot}
        <button
          type="button"
          onClick={onClose}
          aria-label="Close"
          className="glass-ghost-btn w-8 h-8 rounded-xl"
        >
          <X className="w-4 h-4" />
        </button>
      </div>
    </div>
  );
};
