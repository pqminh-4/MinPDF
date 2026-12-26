import React, { useRef } from 'react';
import { Link2, Unlink2, X } from 'lucide-react';
import { useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import type { OpenDocumentTab } from '@/types/pdf';
import { VirtualizedPdfViewport } from './VirtualizedPdfViewport';

interface SplitViewContainerProps {
  primaryTab: OpenDocumentTab;
  jumpRequest: { page: number; nonce: number } | null;
  onJumpToPage: (page: number) => void;
}

export const SplitViewContainer: React.FC<SplitViewContainerProps> = ({
  primaryTab,
  jumpRequest,
  onJumpToPage,
}) => {
  const { t } = useTranslation();
  const splitView = useWorkspaceStore((s) => s.splitView);
  const splitTabId = useWorkspaceStore((s) => s.splitTabId);
  const syncScroll = useWorkspaceStore((s) => s.syncScroll);
  const tabs = useWorkspaceStore((s) => s.tabs);
  const setSplitTabId = useWorkspaceStore((s) => s.setSplitTabId);
  const setSyncScroll = useWorkspaceStore((s) => s.setSyncScroll);
  const toggleSplitView = useWorkspaceStore((s) => s.toggleSplitView);

  const primaryScrollRef = useRef<HTMLDivElement>(null);
  const secondaryScrollRef = useRef<HTMLDivElement>(null);
  const isSyncingRef = useRef(false);

  const secondaryTab = tabs.find((item) => item.id === splitTabId) || primaryTab;

  const syncTarget = (targetRef: React.RefObject<HTMLDivElement | null>, ratio: number) => {
    if (!syncScroll || isSyncingRef.current || !targetRef.current) return;
    isSyncingRef.current = true;
    const el = targetRef.current;
    el.scrollTop = ratio * Math.max(1, el.scrollHeight - el.clientHeight);
    requestAnimationFrame(() => {
      isSyncingRef.current = false;
    });
  };

  if (!splitView) {
    return (
      <VirtualizedPdfViewport
        tab={primaryTab}
        externalScrollRef={primaryScrollRef}
        jumpRequest={jumpRequest}
        onJumpToPage={onJumpToPage}
      />
    );
  }

  return (
    <div className="flex-1 flex h-full min-w-0 relative">
      {/* Left Primary Pane */}
      <div className="flex-1 min-w-0 h-full flex flex-col">
        <VirtualizedPdfViewport
          tab={primaryTab}
          externalScrollRef={primaryScrollRef}
          jumpRequest={jumpRequest}
          onJumpToPage={onJumpToPage}
          onScrollSync={(ratio) => syncTarget(secondaryScrollRef, ratio)}
        />
      </div>

      {/* Editorial Split Divider */}
      <div className="w-[2px] h-full bg-gradient-to-b from-transparent via-[var(--accent-primary)]/45 to-transparent relative shrink-0">
        <button
          onClick={() => setSyncScroll(!syncScroll)}
          title={t.app.syncScroll}
          className="glass-island absolute top-4 -left-4 z-30 w-8 h-8 rounded-full flex items-center justify-center text-[var(--accent-primary)] hover:scale-105"
        >
          {syncScroll ? (
            <Link2 className="w-3.5 h-3.5" />
          ) : (
            <Unlink2 className="w-3.5 h-3.5 text-[#94A3B8]" />
          )}
        </button>
      </div>

      {/* Right Comparison Pane */}
      <div className="flex-1 min-w-0 h-full flex flex-col relative">
        <div className="px-4 pt-2 flex items-center justify-between gap-2 z-20">
          <select
            value={secondaryTab.id}
            onChange={(e) => setSplitTabId(e.target.value)}
            className="obsidian-select rounded-xl px-3 py-1.5 text-xs max-w-xs"
          >
            {tabs.map((item) => (
              <option
                key={item.id}
                value={item.id}
                className="bg-[var(--bg-obsidian-elevated)] text-[var(--chrome-platinum)]"
              >
                {item.name}
              </option>
            ))}
          </select>
          <button
            onClick={toggleSplitView}
            className="glass-pill-btn w-7 h-7 rounded-xl"
            title={t.app.close}
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        <VirtualizedPdfViewport
          tab={secondaryTab}
          isSecondaryPane
          externalScrollRef={secondaryScrollRef}
          onScrollSync={(ratio) => syncTarget(primaryScrollRef, ratio)}
        />
      </div>
    </div>
  );
};
