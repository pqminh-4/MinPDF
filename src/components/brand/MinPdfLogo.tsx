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
      className="relative shrink-0 select-none group/logo transition-transform duration-300 hover:scale-[1.04]"
    >
      <div
        className="absolute inset-0 rounded-[24%] bg-gradient-to-br from-[#22D3EE]/35 via-[#3B82F6]/25 to-transparent blur-md opacity-70 group-hover/logo:opacity-100 transition-opacity pointer-events-none"
        aria-hidden="true"
      />
      <img
        src="/minpdf-logo-512.png"
        alt="MinPDF"
        draggable={false}
        width={size}
        height={size}
        className="relative w-full h-full object-contain drop-shadow-[0_4px_14px_rgba(34,211,238,0.28)]"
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
          <h1 className="text-4xl font-bold tracking-tight text-cyber-gradient leading-none">
            MinPDF Studio
          </h1>
          <div className="mt-1.5 text-[11px] uppercase tracking-[0.22em] text-[#94A3B8]">
            {subtitle || 'Liquid Glass Obsidian • Pro PDF Suite'}
          </div>
        </div>
      </div>
    );
  }

  // Default: Titlebar lockup
  return (
    <div className={`inline-flex items-center gap-2.5 ${className}`}>
      {iconNode}
      <div className="leading-none">
        <div className="text-[13px] font-bold tracking-wide text-cyber-gradient">MinPDF</div>
        {subtitle && (
          <div className="mt-0.5 text-[9px] uppercase tracking-[0.16em] text-[#94A3B8]">
            {subtitle}
          </div>
        )}
      </div>
    </div>
  );
};
