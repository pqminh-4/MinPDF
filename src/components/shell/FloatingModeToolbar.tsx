import React from 'react';
import {
  ArrowUpRight,
  CheckSquare,
  ChevronDown,
  Circle,
  Crop,
  Edit3,
  Eraser,
  FileSignature,
  FormInput,
  GitMerge,
  Hand,
  Highlighter,
  ImagePlus,
  Layers,
  ListFilter,
  Lock,
  MessageSquarePlus,
  Minus,
  MousePointer2,
  PenTool,
  Pentagon,
  Play,
  Ruler,
  ScanText,
  ShieldAlert,
  SlidersHorizontal,
  Sparkles,
  Square,
  Stamp,
  Strikethrough,
  Type,
  Underline,
  Waves,
  ZoomIn,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { TOOL_SHORTCUT_HINT } from '@/services/shortcuts/shortcutRegistry';
import type { ActiveTool } from '@/types/pdf';

interface FloatingModeToolbarProps {
  onInsertImageRequest: () => void;
}

export const FloatingModeToolbar: React.FC<FloatingModeToolbarProps> = ({
  onInsertImageRequest,
}) => {
  const { t } = useTranslation();
  const activeTab = useActiveTab();
  const mode = useWorkspaceStore((s) => s.mode);
  const activeTool = useWorkspaceStore((s) => s.activeTool);
  const setActiveTool = useWorkspaceStore((s) => s.setActiveTool);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const setPresentationMode = useWorkspaceStore((s) => s.setPresentationMode);

  if (!activeTab) return null;

  const toolBtn = (
    tool: ActiveTool,
    icon: React.ReactNode,
    label: string,
    opts?: { compact?: boolean; onClickExtra?: () => void }
  ) => {
    const isActive = activeTool === tool;
    const hint = TOOL_SHORTCUT_HINT[tool];
    const tooltip = hint ? `${label} (${hint})` : label;
    return (
      <button
        key={tool}
        data-active={isActive}
        onClick={() => {
          setActiveTool(tool);
          opts?.onClickExtra?.();
        }}
        title={tooltip}
        aria-label={tooltip}
        className={`glass-ghost-btn h-7 rounded-full text-[11.5px] font-medium shrink-0 ${
          opts?.compact ? 'w-7 px-0' : 'px-2.5'
        }`}
      >
        <span className={isActive ? 'text-[var(--accent-primary-soft)]' : 'text-current'}>{icon}</span>
        {!opts?.compact && <span className="hidden md:inline">{label}</span>}
      </button>
    );
  };

  const divider = <div className="w-px h-3.5 bg-white/[0.09] mx-1 shrink-0" />;

  return (
    <div className="relative z-30 flex justify-center px-4 pt-2 pb-1 pointer-events-none shrink-0">
      <div className="glass-island rounded-full px-1.5 py-1 flex items-center gap-0.5 pointer-events-auto max-w-[94vw] overflow-x-auto no-scrollbar animate-glass-in">
        {mode === 'view' && (
          <>
            {toolBtn('select', <MousePointer2 className="w-3.5 h-3.5" />, t.tools.select)}
            {toolBtn('hand', <Hand className="w-3.5 h-3.5" />, t.tools.hand)}
            {toolBtn('marqueeZoom', <ZoomIn className="w-3.5 h-3.5" />, t.tools.marqueeZoom)}
            {divider}
            {toolBtn('measureDistance', <Ruler className="w-3.5 h-3.5" />, t.tools.measureDistance)}
            {toolBtn('measureArea', <Pentagon className="w-3.5 h-3.5" />, t.tools.measureArea)}
            {divider}
            <button
              onClick={() => setPresentationMode(true)}
              title={`${t.app.presentation} (F5)`}
              className="glass-cta-btn h-7 px-3 rounded-full text-[11.5px] shrink-0"
            >
              <Play className="w-3 h-3 fill-current" />
              <span>{t.app.presentation}</span>
              <span className="hidden lg:inline text-[10px] opacity-75 font-mono">F5</span>
            </button>
          </>
        )}

        {mode === 'annotate' && (
          <>
            {toolBtn('highlight', <Highlighter className="w-3.5 h-3.5" />, t.tools.highlight, {
              compact: true,
            })}
            {toolBtn('underline', <Underline className="w-3.5 h-3.5" />, t.tools.underline, {
              compact: true,
            })}
            {toolBtn('squiggly', <Waves className="w-3.5 h-3.5" />, t.tools.squiggly, {
              compact: true,
            })}
            {toolBtn(
              'strikethrough',
              <Strikethrough className="w-3.5 h-3.5" />,
              t.tools.strikethrough,
              { compact: true }
            )}
            {divider}
            {toolBtn('addText', <Type className="w-3.5 h-3.5" />, t.tools.addText, {
              compact: true,
            })}
            {toolBtn('ink', <PenTool className="w-3.5 h-3.5" />, t.tools.ink, { compact: true })}
            {toolBtn(
              'highlighterInk',
              <Highlighter className="w-3.5 h-3.5" />,
              t.tools.highlighterInk,
              { compact: true }
            )}
            {toolBtn('eraser', <Eraser className="w-3.5 h-3.5" />, t.tools.eraser, {
              compact: true,
            })}
            {divider}
            {toolBtn('rect', <Square className="w-3.5 h-3.5" />, t.tools.rect, { compact: true })}
            {toolBtn('ellipse', <Circle className="w-3.5 h-3.5" />, t.tools.ellipse, {
              compact: true,
            })}
            {toolBtn('arrow', <ArrowUpRight className="w-3.5 h-3.5" />, t.tools.arrow, {
              compact: true,
            })}
            {toolBtn('line', <Minus className="w-3.5 h-3.5" />, t.tools.line, { compact: true })}
            {toolBtn('polygon', <Pentagon className="w-3.5 h-3.5" />, t.tools.polygon, {
              compact: true,
            })}
            {divider}
            {toolBtn('note', <MessageSquarePlus className="w-3.5 h-3.5" />, t.tools.note, {
              compact: true,
            })}
            {toolBtn('callout', <FormInput className="w-3.5 h-3.5" />, t.tools.callout, {
              compact: true,
            })}
            {toolBtn('stamp', <Stamp className="w-3.5 h-3.5" />, t.tools.stamp, { compact: true })}
            {divider}
            {toolBtn(
              'measureDistance',
              <Ruler className="w-3.5 h-3.5" />,
              t.tools.measureDistance,
              { compact: true }
            )}
            {toolBtn(
              'measurePerimeter',
              <ListFilter className="w-3.5 h-3.5" />,
              t.tools.measurePerimeter,
              { compact: true }
            )}
            {toolBtn('measureArea', <Pentagon className="w-3.5 h-3.5" />, t.tools.measureArea, {
              compact: true,
            })}
          </>
        )}

        {mode === 'edit' && (
          <>
            {toolBtn('editText', <Edit3 className="w-3.5 h-3.5" />, t.tools.editText)}
            {toolBtn('addText', <Type className="w-3.5 h-3.5" />, t.tools.addText)}
            <button
              onClick={() => {
                setActiveTool('addImage');
                onInsertImageRequest();
              }}
              data-active={activeTool === 'addImage'}
              title={t.tools.addImage}
              className="glass-ghost-btn h-7 px-2.5 rounded-full text-[11.5px] font-medium shrink-0"
            >
              <ImagePlus
                className={`w-3.5 h-3.5 ${activeTool === 'addImage' ? 'text-[var(--accent-primary-soft)]' : ''}`}
              />
              <span>{t.tools.addImage}</span>
            </button>
            {divider}
            {toolBtn('crop', <Crop className="w-3.5 h-3.5" />, t.tools.crop)}
            <button
              onClick={() => setActiveModal('layout')}
              title={`${t.organizer.watermarkHeader} (Alt+W)`}
              className="glass-ghost-btn h-7 px-2.5 rounded-full text-[11.5px] font-medium shrink-0"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              <span>{t.organizer.watermarkHeader}</span>
            </button>
          </>
        )}

        {mode === 'organize' && (
          <>
            <button
              onClick={() => setActiveModal('organizer')}
              title={`${t.organizer.title} (Alt+O)`}
              className="glass-ghost-btn h-7 px-2.5 rounded-full text-[11.5px] font-medium shrink-0"
            >
              <Layers className="w-3.5 h-3.5" />
              <span>{t.organizer.title}</span>
            </button>
            <button
              onClick={() => setActiveModal('mergeSplit')}
              title={`${t.organizer.mergeSplit} (Alt+M)`}
              className="glass-ghost-btn h-7 px-2.5 rounded-full text-[11.5px] font-medium shrink-0"
            >
              <GitMerge className="w-3.5 h-3.5" />
              <span>{t.organizer.mergeSplit}</span>
            </button>
            {toolBtn('crop', <Crop className="w-3.5 h-3.5" />, t.tools.crop)}
            <button
              onClick={() => setActiveModal('layout')}
              title={`${t.organizer.watermarkHeader} (Alt+W)`}
              className="glass-ghost-btn h-7 px-2.5 rounded-full text-[11.5px] font-medium shrink-0"
            >
              <SlidersHorizontal className="w-3.5 h-3.5" />
              <span>{t.organizer.watermarkHeader}</span>
            </button>
            {divider}
            <button
              onClick={() => setActiveModal('convert')}
              title={`${t.organizer.convertCompress} (Alt+C)`}
              className="glass-cta-btn h-7 px-3 rounded-full text-[11.5px] shrink-0"
            >
              <Sparkles className="w-3.5 h-3.5" />
              <span>{t.organizer.convertCompress}</span>
            </button>
          </>
        )}

        {mode === 'forms' && (
          <>
            {toolBtn('select', <MousePointer2 className="w-3.5 h-3.5" />, t.tools.select)}
            {toolBtn('formText', <FormInput className="w-3.5 h-3.5" />, t.tools.formText)}
            {toolBtn('formCheckbox', <CheckSquare className="w-3.5 h-3.5" />, t.tools.formCheckbox)}
            {toolBtn(
              'formDropdown',
              <ChevronDown className="w-3.5 h-3.5" />,
              t.tools.formDropdown
            )}
            {toolBtn(
              'formSignature',
              <FileSignature className="w-3.5 h-3.5" />,
              t.tools.formSignature
            )}
            {divider}
            <button
              onClick={() => setActiveModal('signature')}
              title={`${t.signature.title} (Alt+S)`}
              className="glass-cta-btn h-7 px-3 rounded-full text-[11.5px] shrink-0"
            >
              <PenTool className="w-3.5 h-3.5" />
              <span>{t.signature.title}</span>
            </button>
          </>
        )}

        {mode === 'security' && (
          <>
            {toolBtn('redactArea', <ShieldAlert className="w-3.5 h-3.5" />, t.tools.redactArea)}
            <button
              onClick={() => setActiveModal('security')}
              title={`${t.security.title} (Alt+P)`}
              className="glass-ghost-btn h-7 px-2.5 rounded-full text-[11.5px] font-medium shrink-0"
            >
              <Lock className="w-3.5 h-3.5" />
              <span>{t.security.title}</span>
            </button>
            {divider}
            <button
              onClick={() => setActiveModal('ocr')}
              title={`${t.ocr.title} (Alt+R)`}
              className="glass-cta-btn h-7 px-3 rounded-full text-[11.5px] shrink-0"
            >
              <ScanText className="w-3.5 h-3.5" />
              <span>{t.ocr.title}</span>
            </button>
          </>
        )}
      </div>
    </div>
  );
};
