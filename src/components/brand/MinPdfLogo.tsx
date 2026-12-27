import React from 'react';

export interface MinPdfLogoProps {
  variant?: 'mark' | 'lockup' | 'hero';
  size?: number;
  subtitle?: string;
  className?: string;
}

export const MinPdfLogo: React.FC<MinPdfLogoProps> = ({
  variant = 'mark',
  size = 32,
  subtitle,
  className = '',
}) => {
  const iconNode = (
    <div
      style={{ width: size, height: size }}
      className="relative shrink-0 select-none rounded-[24%] overflow-hidden border border-[var(--border-hairline)] shadow-sm"
    >
      <img
        src="/minpdf-logo-512.png"
        alt="MinPDF"
        draggable={false}
        width={size}
        height={size}
        className="w-full h-full object-cover"
      />
    </div>
  );

  if (variant === 'mark') {
    return <div className={`inline-flex items-center ${className}`}>{iconNode}</div>;
  }

  if (variant === 'hero') {
    return (
      <div className={`inline-flex items-center gap-4 ${className}`}>
        {iconNode}
        <div className="leading-tight">
          <h1 className="text-3xl sm:text-[34px] font-bold tracking-tight text-[var(--chrome-platinum)] leading-none">
            MinPDF Studio
          </h1>
          <div className="mt-1.5 text-[11px] uppercase tracking-[0.2em] text-[var(--chrome-secondary)]">
            {subtitle || 'Editorial PDF Suite • Rust Native'}
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className={`inline-flex items-center gap-2.5 ${className}`}>
      {iconNode}
      <div className="leading-none">
        <div className="text-[13.5px] font-semibold tracking-tight text-[var(--chrome-platinum)]">
          MinPDF
        </div>
        {subtitle && (
          <div className="mt-0.5 text-[9.5px] uppercase tracking-[0.14em] text-[var(--chrome-muted)]">
            {subtitle}
          </div>
        )}
      </div>
    </div>
  );
};
