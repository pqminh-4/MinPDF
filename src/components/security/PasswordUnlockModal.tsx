import React, { useEffect, useState } from 'react';
import { KeyRound, Lock, X } from 'lucide-react';
import { useTranslation } from '@/i18n/useTranslation';
import { openPdfSourceAsTab } from '@/services/pdf/documentActions';
import { GlassModalShell } from '@/components/common/GlassModalShell';

export interface PendingEncryptedPdf {
  name: string;
  bytes: Uint8Array;
  filePath?: string;
  fileHandle?: FileSystemFileHandle;
}

interface PasswordUnlockModalProps {
  pending: PendingEncryptedPdf | null;
  onClose: () => void;
}

export const PasswordUnlockModal: React.FC<PasswordUnlockModalProps> = ({ pending, onClose }) => {
  const { t } = useTranslation();
  const [password, setPassword] = useState('');
  const [error, setError] = useState('');
  const [busy, setBusy] = useState(false);

  // P2-10: Reset password/error state whenever pending encrypted PDF changes or closes
  useEffect(() => {
    setPassword('');
    setError('');
    setBusy(false);
  }, [pending]);

  if (!pending) return null;

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    setBusy(true);
    setError('');
    const res = await openPdfSourceAsTab(
      { ...pending, lastModified: Date.now() },
      password
    );
    setBusy(false);
    if (res.ok) {
      setPassword('');
      onClose();
    } else {
      setError(t.app.wrongPassword);
    }
  };

  return (
    <GlassModalShell
      open={Boolean(pending)}
      onClose={onClose}
      ariaLabel={t.app.passwordRequired}
      maxWidthClass="max-w-md"
      containerClassName="rounded-[26px]"
    >
      <form onSubmit={handleSubmit} className="p-6 space-y-4">
        <div className="flex items-center justify-between">
          <div className="flex items-center gap-2.5">
            <div className="w-8 h-8 rounded-xl bg-white/[0.045] border border-white/[0.09] flex items-center justify-center">
              <Lock className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <h2 className="text-sm font-semibold text-[#F8FAFC]">{t.app.passwordRequired}</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label={t.app.close}
            className="glass-ghost-btn w-7 h-7 rounded-lg"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>

        <p className="text-xs text-[#94A3B8] truncate">{pending.name}</p>

        <div className="obsidian-input rounded-xl px-3 py-2 flex items-center gap-2">
          <KeyRound className="w-4 h-4 text-[var(--accent-primary)]" />
          <input
            type="password"
            autoFocus
            value={password}
            onChange={(e) => setPassword(e.target.value)}
            placeholder={t.app.enterPassword}
            className="w-full bg-transparent text-xs text-[#F8FAFC] focus:outline-none"
          />
        </div>

        {error && <p className="text-xs text-rose-400">{error}</p>}

        <div className="flex justify-end gap-2">
          <button
            type="button"
            onClick={onClose}
            className="glass-pill-btn px-4 py-2 rounded-xl text-xs"
          >
            {t.app.cancel}
          </button>
          <button
            type="submit"
            disabled={busy || !password}
            className="glass-cta-btn px-5 py-2 rounded-xl text-xs"
          >
            {busy ? '...' : t.app.unlock}
          </button>
        </div>
      </form>
    </GlassModalShell>
  );
};
