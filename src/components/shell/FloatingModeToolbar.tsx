import React from 'react';
import {
  ArrowUpRight,
  CheckSquare,
  ChevronDown,
  Circle,
  Crop,
  Edit3,
  Eraser,
  Eye,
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
  Search,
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
import type { ActiveTool, WorkspaceMode } from '@/types/pdf';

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
  const setMode = useWorkspaceStore((s) => s.setMode);
  const setActiveTool = useWorkspaceStore((s) => s.setActiveTool);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const setRightDock = useWorkspaceStore((s) => s.setRightDock);
  const setPresentationMode = useWorkspaceStore((s) => s.setPresentationMode);

  if (!activeTab) return null;

  const modes: Array<{ id: WorkspaceMode; label: string; icon: React.ReactNode }> = [
    { id: 'view', label: t.modes.view, icon: <Eye className="w-3.5 h-3.5" /> },
    { id: 'annotate', label: t.modes.annotate, icon: <Highlighter className="w-3.5 h-3.5" /> },
    { id: 'edit', label: t.modes.edit, icon: <Edit3 className="w-3.5 h-3.5" /> },
    { id: 'organize', label: t.modes.organize, icon: <Layers className="w-3.5 h-3.5" /> },
    { id: 'forms', label: t.modes.forms, icon: <FileSignature className="w-3.5 h-3.5" /> },
    { id: 'security', label: t.modes.security, icon: <ShieldAlert className="w-3.5 h-3.5" /> },
  ];

  const toolBtn = (tool: ActiveTool, icon: React.ReactNode, label: string, onClickExtra?: () => void) => (
    <button
      key={tool}
      data-active={activeTool === tool}
      onClick={() => {
        setActiveTool(tool);
        onClickExtra?.();
      }}
      title={label}
      className="glass-pill-btn h-8 px-2.5 rounded-xl text-xs shrink-0"
    >
      {icon}
      <span className="hidden xl:inline">{label}</span>
    </button>
  );

  return (
    <div className="relative z-30 flex flex-col items-center gap-1.5 px-4 pt-1 pointer-events-none">
      {/* Mode Switcher Primary Floating Pill */}
      <div className="glass-island rounded-2xl p-1 flex items-center gap-1 pointer-events-auto max-w-full overflow-x-auto">
        {modes.map((m) => (
          <button
            key={m.id}
            data-active={mode === m.id}
            onClick={() => setMode(m.id)}
            className="glass-pill-btn h-8 px-3 rounded-xl text-xs font-medium shrink-0"
          >
            <span className={mode === m.id ? 'text-[#22D3EE]' : 'text-[#94A3B8]'}>{m.icon}</span>
            <span>{m.label}</span>
          </button>
        ))}

        <div className="w-px h-5 bg-white/10 mx-1" />

        <button
          onClick={() => setRightDock(true, 'search')}
          title={`${t.docks.search} (Ctrl+F)`}
          className="glass-pill-btn h-8 px-2.5 rounded-xl text-xs shrink-0"
        >
          <Search className="w-3.5 h-3.5 text-[#22D3EE]" />
          <span className="hidden md:inline">{t.docks.search}</span>
        </button>

        <button
          onClick={() => setActiveModal('convert')}
          title={t.organizer.convertCompress}
          className="glass-pill-btn h-8 px-2.5 rounded-xl text-xs shrink-0"
        >
          <Sparkles className="w-3.5 h-3.5 text-[#3B82F6]" />
          <span className="hidden lg:inline">{t.organizer.convertCompress}</span>
        </button>
      </div>

      {/* Contextual Sub-Tool Floating Bar */}
      <div className="glass-island rounded-2xl px-2 py-1 flex items-center gap-1 pointer-events-auto max-w-[92vw] overflow-x-auto animate-glass-in">
        {mode === 'view' && (
          <>
            {toolBtn('select', <MousePointer2 className="w-3.5 h-3.5" />, t.tools.select)}
            {toolBtn('hand', <Hand className="w-3.5 h-3.5" />, t.tools.hand)}
            {toolBtn('marqueeZoom', <ZoomIn className="w-3.5 h-3.5" />, t.tools.marqueeZoom)}
            <div className="w-px h-5 bg-white/10 mx-1" />
            {toolBtn('measureDistance', <Ruler className="w-3.5 h-3.5 text-[#22D3EE]" />, t.tools.measureDistance)}
            {toolBtn('measureArea', <Pentagon className="w-3.5 h-3.5 text-[#3B82F6]" />, t.tools.measureArea)}
            <div className="w-px h-5 bg-white/10 mx-1" />
            <button
              onClick={() => setPresentationMode(true)}
              title={`${t.app.presentation} (F5)`}
              className="glass-cta-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <Play className="w-3.5 h-3.5 fill-current" />
              <span>{t.app.presentation} (F5)</span>
            </button>
          </>
        )}

        {mode === 'annotate' && (
          <>
            {toolBtn('highlight', <Highlighter className="w-3.5 h-3.5 text-amber-300" />, t.tools.highlight)}
            {toolBtn('underline', <Underline className="w-3.5 h-3.5 text-[#22D3EE]" />, t.tools.underline)}
            {toolBtn('squiggly', <Waves className="w-3.5 h-3.5 text-rose-400" />, t.tools.squiggly)}
            {toolBtn('strikethrough', <Strikethrough className="w-3.5 h-3.5 text-rose-300" />, t.tools.strikethrough)}
            <div className="w-px h-5 bg-white/10 mx-0.5" />
            {toolBtn('addText', <Type className="w-3.5 h-3.5 text-[#3B82F6]" />, t.tools.addText)}
            {toolBtn('ink', <PenTool className="w-3.5 h-3.5 text-[#22D3EE]" />, t.tools.ink)}
            {toolBtn('highlighterInk', <Highlighter className="w-3.5 h-3.5 text-emerald-300" />, t.tools.highlighterInk)}
            {toolBtn('eraser', <Eraser className="w-3.5 h-3.5" />, t.tools.eraser)}
            <div className="w-px h-5 bg-white/10 mx-0.5" />
            {toolBtn('rect', <Square className="w-3.5 h-3.5" />, t.tools.rect)}
            {toolBtn('ellipse', <Circle className="w-3.5 h-3.5" />, t.tools.ellipse)}
            {toolBtn('arrow', <ArrowUpRight className="w-3.5 h-3.5" />, t.tools.arrow)}
            {toolBtn('line', <Minus className="w-3.5 h-3.5" />, t.tools.line)}
            {toolBtn('polygon', <Pentagon className="w-3.5 h-3.5" />, t.tools.polygon)}
            <div className="w-px h-5 bg-white/10 mx-0.5" />
            {toolBtn('note', <MessageSquarePlus className="w-3.5 h-3.5 text-amber-300" />, t.tools.note)}
            {toolBtn('callout', <FormInput className="w-3.5 h-3.5 text-[#22D3EE]" />, t.tools.callout)}
            {toolBtn('stamp', <Stamp className="w-3.5 h-3.5 text-emerald-400" />, t.tools.stamp)}
            <div className="w-px h-5 bg-white/10 mx-0.5" />
            {toolBtn('measureDistance', <Ruler className="w-3.5 h-3.5 text-[#22D3EE]" />, t.tools.measureDistance)}
            {toolBtn('measurePerimeter', <ListFilter className="w-3.5 h-3.5" />, t.tools.measurePerimeter)}
            {toolBtn('measureArea', <Pentagon className="w-3.5 h-3.5 text-[#3B82F6]" />, t.tools.measureArea)}
          </>
        )}

        {mode === 'edit' && (
          <>
            {toolBtn('editText', <Edit3 className="w-3.5 h-3.5 text-[#22D3EE]" />, t.tools.editText)}
            {toolBtn('addText', <Type className="w-3.5 h-3.5 text-[#3B82F6]" />, t.tools.addText)}
            <button
              onClick={() => {
                setActiveTool('addImage');
                onInsertImageRequest();
              }}
              data-active={activeTool === 'addImage'}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <ImagePlus className="w-3.5 h-3.5 text-emerald-400" />
              <span>{t.tools.addImage}</span>
            </button>
            <div className="w-px h-5 bg-white/10 mx-0.5" />
            {toolBtn('crop', <Crop className="w-3.5 h-3.5 text-amber-300" />, t.tools.crop)}
            <button
              onClick={() => setActiveModal('layout')}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <SlidersHorizontal className="w-3.5 h-3.5 text-[#22D3EE]" />
              <span>{t.organizer.watermarkHeader}</span>
            </button>
          </>
        )}

        {mode === 'organize' && (
          <>
            <button
              onClick={() => setActiveModal('organizer')}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <Layers className="w-3.5 h-3.5 text-[#22D3EE]" />
              <span>{t.organizer.title}</span>
            </button>
            <button
              onClick={() => setActiveModal('mergeSplit')}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <GitMerge className="w-3.5 h-3.5 text-[#3B82F6]" />
              <span>{t.organizer.mergeSplit}</span>
            </button>
            {toolBtn('crop', <Crop className="w-3.5 h-3.5 text-amber-300" />, t.tools.crop)}
            <button
              onClick={() => setActiveModal('layout')}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <SlidersHorizontal className="w-3.5 h-3.5 text-emerald-400" />
              <span>{t.organizer.watermarkHeader}</span>
            </button>
            <button
              onClick={() => setActiveModal('convert')}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <Sparkles className="w-3.5 h-3.5 text-[#22D3EE]" />
              <span>{t.organizer.convertCompress}</span>
            </button>
          </>
        )}

        {mode === 'forms' && (
          <>
            {toolBtn('select', <MousePointer2 className="w-3.5 h-3.5" />, t.tools.select)}
            {toolBtn('formText', <FormInput className="w-3.5 h-3.5 text-[#22D3EE]" />, t.tools.formText)}
            {toolBtn('formCheckbox', <CheckSquare className="w-3.5 h-3.5 text-emerald-400" />, t.tools.formCheckbox)}
            {toolBtn('formDropdown', <ChevronDown className="w-3.5 h-3.5 text-[#3B82F6]" />, t.tools.formDropdown)}
            {toolBtn('formSignature', <FileSignature className="w-3.5 h-3.5 text-amber-300" />, t.tools.formSignature)}
            <div className="w-px h-5 bg-white/10 mx-0.5" />
            <button
              onClick={() => setActiveModal('signature')}
              className="glass-cta-btn h-8 px-3.5 rounded-xl text-xs shrink-0"
            >
              <PenTool className="w-3.5 h-3.5" />
              <span>{t.signature.title}</span>
            </button>
          </>
        )}

        {mode === 'security' && (
          <>
            {toolBtn('redactArea', <ShieldAlert className="w-3.5 h-3.5 text-rose-400" />, t.tools.redactArea)}
            <button
              onClick={() => setActiveModal('security')}
              className="glass-pill-btn h-8 px-3 rounded-xl text-xs shrink-0"
            >
              <Lock className="w-3.5 h-3.5 text-[#22D3EE]" />
              <span>{t.security.title}</span>
            </button>
            <button
              onClick={() => setActiveModal('ocr')}
              className="glass-cta-btn h-8 px-3.5 rounded-xl text-xs shrink-0"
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
