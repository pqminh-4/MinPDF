import React, { useEffect, useState } from 'react';
import {
  CheckCircle2,
  Lock,
  LockOpen,
  Save,
  ShieldAlert,
  ShieldCheck,
  Trash2,
  X,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import {
  getPlatformBridge,
  type NativePdfEncryptionInfo,
} from '@/services/platform/platformBridge';
import { serializeEditedPdf } from '@/services/pdf/pdfSerializer';
import { reloadTabWithNewBytes } from '@/services/pdf/documentActions';
import { verifyPdfDigitalSignaturesAsync } from '@/services/pdf/digitalSignatureService';
import { GlassModalShell } from '@/components/common/GlassModalShell';
import type { DigitalSignatureVerification } from '@/types/pdf';

export const SecurityMetadataModal: React.FC = () => {
  const { t, lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const setMetadata = useWorkspaceStore((s) => s.setMetadata);
  const pushUndoCheckpoint = useWorkspaceStore((s) => s.pushUndoCheckpoint);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const activeTab = useActiveTab();

  const [userPassword, setUserPassword] = useState('');
  const [ownerPassword, setOwnerPassword] = useState('');
  const [allowPrint, setAllowPrint] = useState(true);
  const [allowCopy, setAllowCopy] = useState(false);
  const [allowModify, setAllowModify] = useState(false);
  const [allowAnnotate, setAllowAnnotate] = useState(true);
  const [busy, setBusy] = useState(false);

  const [digitalSigs, setDigitalSigs] = useState<DigitalSignatureVerification[]>([]);
  const [encryptionInfo, setEncryptionInfo] = useState<NativePdfEncryptionInfo | null>(null);

  useEffect(() => {
    if (activeModal !== 'security' || !activeTab) {
      setDigitalSigs([]);
      setEncryptionInfo(null);
      // P2-10: Clear sensitive password inputs from React state on modal close / tab change
      setUserPassword('');
      setOwnerPassword('');
      return;
    }
    let cancelled = false;
    const activeBridge = getPlatformBridge();
    void Promise.all([
      verifyPdfDigitalSignaturesAsync(activeTab.bytes, activeTab.password),
      activeBridge.inspectEncryption(activeTab.bytes).catch(() => null),
    ]).then(([sigs, enc]) => {
      if (!cancelled) {
        setDigitalSigs(sigs);
        setEncryptionInfo(enc);
      }
    });
    return () => {
      cancelled = true;
    };
  }, [activeModal, activeTab?.id, activeTab?.byteVersion, activeTab?.bytes, activeTab?.password]);

  if (activeModal !== 'security' || !activeTab) return null;

  const meta = activeTab.edits.metadata;
  const bridge = getPlatformBridge();

  const handleEncryptAndSave = async () => {
    if (!userPassword.trim() && !ownerPassword.trim()) return;
    setBusy(true);
    try {
      const merged = await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
        password: activeTab.password,
      });
      const encrypted = await bridge.encryptPdf(
        merged,
        {
          userPassword,
          ownerPassword,
          allowPrint,
          allowCopy,
          allowModify,
          allowAnnotate,
        },
        activeTab.password
      );
      const outName = activeTab.name.replace(/\.pdf$/i, '') + '_protected.pdf';
      const res = await bridge.savePdfAs(outName, encrypted);
      if (res.success) {
        pushToast(t.notifications.savedSuccess, 'emerald');
        setActiveModal(null);
      }
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleRemovePassword = async () => {
    setBusy(true);
    try {
      const merged = activeTab.isDirty
        ? await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
            password: activeTab.password,
          })
        : activeTab.bytes;
      const decrypted = await bridge.decryptPdf(merged, activeTab.password);
      const outName = activeTab.name.replace(/\.pdf$/i, '') + '_unlocked.pdf';
      const res = await bridge.savePdfAs(outName, decrypted);
      if (res.success) {
        await reloadTabWithNewBytes(activeTab.id, decrypted, {
          filePath: res.filePath,
          fileHandle: res.fileHandle,
          name: res.fileName || outName,
          password: null,
          resetEdits: true,
          markClean: true,
          isEncryptedOverride: false,
        });
        setEncryptionInfo({
          isEncrypted: false,
          version: 0,
          revision: 0,
          keyBits: 0,
          hasUserPassword: false,
          permissions: {
            print: true,
            highResPrint: true,
            modify: true,
            copy: true,
            annotate: true,
            fillForms: true,
            extractAccessibility: true,
            assemble: true,
          },
        });
        pushToast(
          lang === 'vi'
            ? 'Đã gỡ bỏ mật khẩu bảo vệ thành công'
            : 'PDF password protection removed',
          'emerald'
        );
      }
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleUpdateMetadataNow = async () => {
    setBusy(true);
    try {
      const baseBytes = activeTab.isDirty
        ? await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
            password: activeTab.password,
          })
        : activeTab.bytes;
      const updated = await bridge.updateMetadata(baseBytes, meta, activeTab.password);
      await reloadTabWithNewBytes(activeTab.id, updated, {
        resetEdits: true,
        markClean: false,
      });
      pushToast(
        lang === 'vi'
          ? 'Đã cập nhật Metadata vào tài liệu (nhấn Ctrl+S để lưu ra đĩa)'
          : 'Metadata updated in document (press Ctrl+S to save to disk)',
        'emerald'
      );
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  const handleScrubMetadata = async () => {
    setBusy(true);
    try {
      // Serialize unsaved edits first so scrubbing never drops pending annotations/textEdits!
      const baseBytes = activeTab.isDirty
        ? await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
            password: activeTab.password,
          })
        : activeTab.bytes;
      const scrubbed = await bridge.scrubMetadata(baseBytes, activeTab.password);
      setMetadata({
        title: '',
        author: '',
        subject: '',
        keywords: '',
        creator: '',
        producer: '',
      });
      await reloadTabWithNewBytes(activeTab.id, scrubbed, {
        resetEdits: true,
        markClean: false,
      });
      pushToast(t.notifications.metadataScrubbed, 'emerald');
    } catch (err) {
      pushToast(String(err), 'rose');
    } finally {
      setBusy(false);
    }
  };

  return (
    <GlassModalShell
      open={activeModal === 'security'}
      onClose={() => setActiveModal(null)}
      ariaLabel={t.security.title}
      maxWidthClass="max-w-4xl"
      containerClassName="max-h-[88vh] rounded-[26px] flex flex-col"
    >
        <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-white/[0.045] border border-white/[0.09] flex items-center justify-center">
              <Lock className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <h2 className="text-sm font-semibold text-[#F8FAFC]">{t.security.title}</h2>
          </div>
          <button
            onClick={() => setActiveModal(null)}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-6 space-y-5">
          {/* PKCS#7 / PAdES Digital Signature Verification Inspector */}
          <section className="glass-well rounded-2xl p-5 space-y-3">
            <div className="flex items-center justify-between">
              <h3 className="text-sm font-semibold text-[var(--accent-primary)] flex items-center gap-2">
                <ShieldCheck className="w-4 h-4" />
                <span>
                  {lang === 'vi'
                    ? 'Xác Thực Chữ Ký Số Mật Mã (PKCS#7 / PAdES)'
                    : 'Cryptographic Digital Signature Verification (PKCS#7 / PAdES)'}
                </span>
              </h3>
              <button
                onClick={() => setActiveModal('signature')}
                className="glass-pill-btn px-3 py-1 rounded-xl text-xs text-[var(--accent-primary)]"
              >
                {lang === 'vi' ? '+ Ký số mới' : '+ Add Digital Signature'}
              </button>
            </div>

            {digitalSigs.length === 0 ? (
              <p className="text-xs text-[#64748B]">
                {lang === 'vi'
                  ? 'Không tìm thấy chữ ký số mật mã nào được nhúng trong tài liệu này.'
                  : 'No cryptographic PKCS#7/PAdES digital signatures found in this document.'}
              </p>
            ) : (
              <div className="grid grid-cols-1 gap-3">
                {digitalSigs.map((sig) => {
                  const status =
                    sig.verificationStatus ??
                    (sig.signatureIntact
                      ? sig.coversWholeDocument
                        ? sig.certificateSelfSigned
                          ? 'selfSignedValid'
                          : 'trustedValid'
                        : 'modifiedAfterSigning'
                      : 'invalid');
                  const isValid = status === 'trustedValid' || status === 'selfSignedValid';
                  const isWarn = status === 'modifiedAfterSigning' || status === 'legacyUnverified';
                  const statusLabel =
                    status === 'trustedValid'
                      ? lang === 'vi'
                        ? 'Hợp lệ & Tin cậy (CA)'
                        : 'Valid & Trusted (CA)'
                      : status === 'selfSignedValid'
                      ? lang === 'vi'
                        ? 'Hợp lệ (Tự ký)'
                        : 'Valid (Self-Signed)'
                      : status === 'modifiedAfterSigning'
                      ? lang === 'vi'
                        ? 'Đã sửa sau khi ký'
                        : 'Modified After Signing'
                      : status === 'legacyUnverified'
                      ? lang === 'vi'
                        ? 'Định dạng cũ chưa xác thực'
                        : 'Legacy Unverified'
                      : lang === 'vi'
                      ? 'Không hợp lệ / Bị giả mạo'
                      : 'Invalid / Tampered';
                  return (
                    <div
                      key={sig.id}
                      className={`rounded-2xl p-3.5 border text-xs space-y-1.5 ${
                        isValid
                          ? 'bg-emerald-500/10 border-emerald-400/40'
                          : isWarn
                          ? 'bg-amber-500/10 border-amber-400/40'
                          : 'bg-rose-500/10 border-rose-400/45'
                      }`}
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-bold text-[#E2E8F0] flex items-center gap-1.5">
                          {isValid ? (
                            <CheckCircle2 className="w-4 h-4 text-emerald-400" />
                          ) : (
                            <ShieldAlert
                              className={`w-4 h-4 ${isWarn ? 'text-amber-300' : 'text-rose-400'}`}
                            />
                          )}
                          <span>{sig.signerName}</span>
                        </span>
                        <div className="flex flex-wrap items-center gap-1.5">
                          <span
                            className={`px-2 py-0.5 rounded-full text-[10px] font-semibold border ${
                              isValid
                                ? 'bg-emerald-500/15 border-emerald-400/35 text-emerald-300'
                                : isWarn
                                ? 'bg-amber-500/15 border-amber-400/35 text-amber-300'
                                : 'bg-rose-500/15 border-rose-400/35 text-rose-300'
                            }`}
                          >
                            {statusLabel}
                          </span>
                          {sig.algorithm && (
                            <span className="px-2 py-0.5 rounded-full text-[10px] font-mono bg-[var(--surface-card)] border border-[var(--border-hairline)] text-[#CBD5E1]">
                              {sig.algorithm}
                            </span>
                          )}
                          <span className="px-2 py-0.5 rounded-full text-[10px] font-mono bg-[var(--surface-card)] border border-[var(--border-hairline)] text-[var(--accent-primary)]">
                            {sig.subFilter}
                          </span>
                        </div>
                      </div>
                      <div className="grid grid-cols-1 sm:grid-cols-2 gap-1 text-[11px] text-[#CBD5E1]">
                        <div>
                          <span className="text-[#94A3B8]">Issuer: </span>
                          {sig.issuerName}
                          {sig.certificateSelfSigned && (
                            <span className="ml-1 text-amber-300">(Self-Signed)</span>
                          )}
                          {sig.chainVerified !== undefined && (
                            <span
                              className={`ml-1.5 text-[10px] font-mono ${
                                sig.chainVerified ? 'text-emerald-300' : 'text-rose-300'
                              }`}
                            >
                              {sig.chainVerified
                                ? `• X.509 Chain OK (${sig.chainLength ?? 1})`
                                : '• X.509 Chain Broken'}
                            </span>
                          )}
                          {sig.certificateExpired && (
                            <span className="ml-1.5 text-[10px] text-amber-300 font-semibold">
                              • {lang === 'vi' ? 'Hết hạn' : 'Expired'}
                            </span>
                          )}
                        </div>
                        {sig.signingTime && (
                          <div>
                            <span className="text-[#94A3B8]">Signed: </span>
                            {sig.signingTime}
                          </div>
                        )}
                        {sig.reason && (
                          <div>
                            <span className="text-[#94A3B8]">Reason: </span>
                            {sig.reason}
                          </div>
                        )}
                        {sig.location && (
                          <div>
                            <span className="text-[#94A3B8]">Location: </span>
                            {sig.location}
                          </div>
                        )}
                      </div>
                      <div className="text-[10px] font-mono text-[#94A3B8] truncate">
                        SHA-256: {sig.sha256Fingerprint || 'N/A'} • ByteRange: [
                        {sig.byteRange.join(', ')}]
                      </div>
                      {sig.verificationDetail && !sig.error && (
                        <div className="text-[11px] text-[#94A3B8]">{sig.verificationDetail}</div>
                      )}
                      {sig.error && <div className="text-[11px] text-rose-300">{sig.error}</div>}
                    </div>
                  );
                })}
              </div>
            )}
          </section>

          <div className="grid grid-cols-1 md:grid-cols-2 gap-5">
            {/* Encryption & Remove Password Section */}
            <section className="glass-well rounded-2xl p-5 space-y-3.5">
              <div className="flex items-center justify-between gap-2">
                <h3 className="text-sm font-semibold text-[var(--accent-primary)] flex items-center gap-2">
                  <ShieldCheck className="w-4 h-4" />
                  <span>{t.security.passwordSection}</span>
                </h3>
                {encryptionInfo?.isEncrypted && (
                  <span className="px-2 py-0.5 rounded-full text-[10px] font-mono bg-[var(--accent-primary-bg)] border border-[var(--border-accent)] text-[var(--accent-primary)]">
                    {encryptionInfo.version <= 3
                      ? `RC4-${encryptionInfo.keyBits}`
                      : `AES-${encryptionInfo.keyBits}`}{' '}
                    R={encryptionInfo.revision}
                  </span>
                )}
              </div>

              <div>
                <label className="text-xs text-[#94A3B8] block mb-1">
                  {t.security.userPassword}
                </label>
                <input
                  type="password"
                  value={userPassword}
                  onChange={(e) => setUserPassword(e.target.value)}
                  placeholder="••••••••"
                  className="glass-well w-full rounded-xl px-3 py-2 text-xs text-[#E2E8F0] focus:outline-none"
                />
              </div>

              <div>
                <label className="text-xs text-[#94A3B8] block mb-1">
                  {t.security.ownerPassword}
                </label>
                <input
                  type="password"
                  value={ownerPassword}
                  onChange={(e) => setOwnerPassword(e.target.value)}
                  placeholder="••••••••"
                  className="glass-well w-full rounded-xl px-3 py-2 text-xs text-[#E2E8F0] focus:outline-none"
                />
              </div>

              <div className="space-y-2 pt-1 text-xs text-[#CBD5E1]">
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={allowPrint}
                    onChange={(e) => setAllowPrint(e.target.checked)}
                    className="accent-[var(--accent-primary)]"
                  />
                  <span>{t.security.allowPrint}</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={allowCopy}
                    onChange={(e) => setAllowCopy(e.target.checked)}
                    className="accent-[var(--accent-primary)]"
                  />
                  <span>{t.security.allowCopy}</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={allowModify}
                    onChange={(e) => setAllowModify(e.target.checked)}
                    className="accent-[var(--accent-primary)]"
                  />
                  <span>{t.security.allowModify}</span>
                </label>
                <label className="flex items-center gap-2 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={allowAnnotate}
                    onChange={(e) => setAllowAnnotate(e.target.checked)}
                    className="accent-[var(--accent-primary)]"
                  />
                  <span>{t.security.allowAnnotate}</span>
                </label>
              </div>

              <button
                disabled={busy || (!userPassword && !ownerPassword)}
                onClick={handleEncryptAndSave}
                className="glass-cta-btn w-full py-2.5 rounded-2xl text-xs mt-2"
              >
                <Lock className="w-3.5 h-3.5" />
                <span>{busy ? '...' : t.security.encryptAndSave}</span>
              </button>

              {(activeTab.password || meta.isEncrypted || encryptionInfo?.isEncrypted) && (
                <button
                  disabled={busy}
                  onClick={handleRemovePassword}
                  className="glass-pill-btn w-full py-2 rounded-2xl text-xs text-amber-300 border-amber-400/35"
                >
                  <LockOpen className="w-3.5 h-3.5" />
                  <span>
                    {lang === 'vi'
                      ? 'Gỡ mật khẩu & Lưu bản không mã hóa'
                      : 'Remove Password & Save Unlocked Copy'}
                  </span>
                </button>
              )}
            </section>

            {/* Metadata Inspector & Scrubber */}
            <section className="glass-well rounded-2xl p-5 space-y-3">
              <h3 className="text-sm font-semibold text-[var(--accent-secondary)]">{t.security.metadataSection}</h3>

              {(
                [
                  ['title', t.security.metaTitle],
                  ['author', t.security.metaAuthor],
                  ['subject', t.security.metaSubject],
                  ['keywords', t.security.metaKeywords],
                  ['creator', t.security.metaCreator],
                  ['producer', lang === 'vi' ? 'Trình xuất (Producer)' : 'Producer'],
                ] as const
              ).map(([key, label]) => (
                <div key={key}>
                  <label className="text-[11px] text-[#94A3B8] block mb-1">{label}</label>
                  <input
                    value={meta[key] || ''}
                    onFocus={() => pushUndoCheckpoint()}
                    onChange={(e) => setMetadata({ [key]: e.target.value }, false)}
                    className="glass-well w-full rounded-xl px-3 py-1.5 text-xs text-[#E2E8F0] focus:outline-none"
                  />
                </div>
              ))}

              <div className="pt-2 flex flex-col gap-2">
                <button
                  disabled={busy}
                  onClick={handleUpdateMetadataNow}
                  className="glass-pill-btn w-full py-2 rounded-xl text-xs text-[var(--accent-primary)] border-[var(--border-accent)]"
                >
                  <Save className="w-3.5 h-3.5" />
                  <span>{t.security.updateMetadata}</span>
                </button>
                <button
                  disabled={busy}
                  onClick={handleScrubMetadata}
                  className="glass-pill-btn w-full py-2 rounded-xl text-xs text-rose-300 border-rose-500/35 hover:!bg-rose-500/15"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                  <span>{t.security.scrubMetadata}</span>
                </button>
              </div>
            </section>
          </div>
        </div>
    </GlassModalShell>
  );
};
