import React, { useEffect, useRef, useState } from 'react';
import {
  Check,
  Download,
  Eraser,
  FileKey2,
  ImagePlus,
  KeyRound,
  PenTool,
  ShieldCheck,
  Sparkles,
  Trash2,
  Type,
  X,
} from 'lucide-react';
import { useActiveTab, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { useTranslation } from '@/i18n/useTranslation';
import { removeWhiteBackgroundFromImageData } from '@/utils/measurementUtils';
import { FontPicker } from '@/components/common/FontPicker';
import {
  ensureFontLoadedForDisplay,
  resolveCssFontFamily,
} from '@/services/fonts/fontRegistryService';
import type { FontFamilyChoice } from '@/types/pdf';
import {
  generateSelfSignedPkcs12Async,
  parsePkcs12CertificateAsync,
  signPdfWithPkcs12,
  type ParsedPkcs12Certificate,
} from '@/services/pdf/digitalSignatureService';
import { serializeEditedPdf } from '@/services/pdf/pdfSerializer';
import { openPdfSourceAsTab } from '@/services/pdf/documentActions';
import {
  getPlatformBridge,
  type SigningKeyAlgorithm,
} from '@/services/platform/platformBridge';
import { GlassModalShell } from '@/components/common/GlassModalShell';

const INK_COLORS = ['#0F172A', '#1D4ED8', '#0284C7', '#BE123C'];

export const SignatureStudioModal: React.FC = () => {
  const { t, lang } = useTranslation();
  const activeModal = useWorkspaceStore((s) => s.activeModal);
  const setActiveModal = useWorkspaceStore((s) => s.setActiveModal);
  const savedSignatures = useWorkspaceStore((s) => s.savedSignatures);
  const authorName = useWorkspaceStore((s) => s.authorName);
  const saveSignatureToVault = useWorkspaceStore((s) => s.saveSignatureToVault);
  const deleteSignatureFromVault = useWorkspaceStore((s) => s.deleteSignatureFromVault);
  const setActiveSignatureToPlace = useWorkspaceStore((s) => s.setActiveSignatureToPlace);
  const pushToast = useWorkspaceStore((s) => s.pushToast);
  const activeTab = useActiveTab();

  const [tab, setTab] = useState<'draw' | 'type' | 'image' | 'pkcs7'>('draw');
  const [inkColor, setInkColor] = useState('#0F172A');
  const [signerName, setSignerName] = useState(() => (authorName !== 'MinPDF User' ? authorName : ''));
  const [typedText, setTypedText] = useState(() => (authorName !== 'MinPDF User' ? authorName : ''));
  const [typedFont, setTypedFont] = useState<FontFamilyChoice>('__signature_script__');
  const [showTimestamp, setShowTimestamp] = useState(true);
  const [removeBg, setRemoveBg] = useState(true);
  const [uploadedPreview, setUploadedPreview] = useState<string | null>(null);
  const [hasStroke, setHasStroke] = useState(false);

  // PKCS#7 / PAdES X.509 Certificate Signing State
  const [p12Bytes, setP12Bytes] = useState<Uint8Array | null>(null);
  const [p12Name, setP12Name] = useState('');
  const [p12Password, setP12Password] = useState('');
  const [certInfo, setCertInfo] = useState<ParsedPkcs12Certificate | null>(null);
  const [certError, setCertError] = useState('');
  const [subFilter, setSubFilter] = useState<'ETSI.CAdES.detached' | 'adbe.pkcs7.detached'>(
    'ETSI.CAdES.detached'
  );
  const [signReason, setSignReason] = useState(
    lang === 'vi' ? 'Phê duyệt & Xác nhận tài liệu' : 'Approved & Certified'
  );
  const [signLocation, setSignLocation] = useState('Vietnam');
  const [signContact, setSignContact] = useState('');
  const [includeVisualSeal, setIncludeVisualSeal] = useState(true);
  const [genOrg, setGenOrg] = useState('');
  const [genPass, setGenPass] = useState('');
  const [genAlgorithm, setGenAlgorithm] = useState<SigningKeyAlgorithm>(() =>
    getPlatformBridge().isDesktop ? 'ecdsaP256' : 'rsa2048'
  );
  const [signingBusy, setSigningBusy] = useState(false);

  const canvasRef = useRef<HTMLCanvasElement>(null);
  const drawingRef = useRef(false);
  const lastPtRef = useRef<{ x: number; y: number } | null>(null);

  // P2-10: Clear sensitive PKCS#12 buffer & passphrases when closing modal
  useEffect(() => {
    if (activeModal !== 'signature') {
      setP12Bytes(null);
      setP12Name('');
      setP12Password('');
      setCertInfo(null);
      setCertError('');
      setGenPass('');
      return;
    }
    if (tab === 'draw') {
      const c = canvasRef.current;
      if (c) {
        const ctx = c.getContext('2d');
        ctx?.clearRect(0, 0, c.width, c.height);
        setHasStroke(false);
      }
    }
  }, [activeModal, tab]);

  if (activeModal !== 'signature') return null;

  const getCanvasPoint = (e: React.PointerEvent<HTMLCanvasElement>) => {
    const c = canvasRef.current!;
    const r = c.getBoundingClientRect();
    return {
      x: ((e.clientX - r.left) / r.width) * c.width,
      y: ((e.clientY - r.top) / r.height) * c.height,
    };
  };

  const handlePadDown = (e: React.PointerEvent<HTMLCanvasElement>) => {
    drawingRef.current = true;
    e.currentTarget.setPointerCapture(e.pointerId);
    lastPtRef.current = getCanvasPoint(e);
    setHasStroke(true);
  };

  const handlePadMove = (e: React.PointerEvent<HTMLCanvasElement>) => {
    if (!drawingRef.current || !lastPtRef.current) return;
    const c = canvasRef.current;
    const ctx = c?.getContext('2d');
    if (!c || !ctx) return;
    const nextPt = getCanvasPoint(e);
    ctx.strokeStyle = inkColor;
    ctx.lineWidth = Math.max(2.2, (e.pressure || 0.5) * 4.5);
    ctx.lineCap = 'round';
    ctx.lineJoin = 'round';
    ctx.beginPath();
    ctx.moveTo(lastPtRef.current.x, lastPtRef.current.y);
    ctx.lineTo(nextPt.x, nextPt.y);
    ctx.stroke();
    lastPtRef.current = nextPt;
  };

  const handlePadUp = () => {
    drawingRef.current = false;
    lastPtRef.current = null;
  };

  const clearPad = () => {
    const c = canvasRef.current;
    const ctx = c?.getContext('2d');
    if (c && ctx) ctx.clearRect(0, 0, c.width, c.height);
    setHasStroke(false);
  };

  const resolveSignatureFontCss = (ff: FontFamilyChoice) =>
    ff === '__signature_script__'
      ? '"Dancing Script", "Brush Script MT", Georgia, cursive'
      : resolveCssFontFamily(ff);

  const buildTypedSignaturePng = (): string => {
    const c = document.createElement('canvas');
    c.width = 560;
    c.height = 180;
    const ctx = c.getContext('2d')!;
    ctx.clearRect(0, 0, c.width, c.height);
    ctx.fillStyle = inkColor;
    ctx.font = `700 64px ${resolveSignatureFontCss(typedFont)}`;
    ctx.textBaseline = 'middle';
    ctx.textAlign = 'center';
    ctx.fillText(typedText.trim() || signerName, c.width / 2, c.height / 2);
    return c.toDataURL('image/png');
  };

  const handleImageFile = async (file: File) => {
    const bitmap = await createImageBitmap(file);
    const c = document.createElement('canvas');
    const maxW = 540;
    const ratio = Math.min(1, maxW / bitmap.width);
    c.width = Math.round(bitmap.width * ratio);
    c.height = Math.round(bitmap.height * ratio);
    const ctx = c.getContext('2d')!;
    ctx.drawImage(bitmap, 0, 0, c.width, c.height);
    bitmap.close();
    if (removeBg) {
      const imgData = ctx.getImageData(0, 0, c.width, c.height);
      const stripped = removeWhiteBackgroundFromImageData(imgData, 218);
      ctx.putImageData(stripped, 0, 0);
    }
    setUploadedPreview(c.toDataURL('image/png'));
  };

  const handleSaveAndPlace = (placeImmediately: boolean) => {
    if (tab === 'pkcs7') return;
    let dataUrl: string;
    if (tab === 'draw') {
      if (!hasStroke || !canvasRef.current) return;
      dataUrl = canvasRef.current.toDataURL('image/png');
    } else if (tab === 'type') {
      dataUrl = buildTypedSignaturePng();
    } else {
      if (!uploadedPreview) return;
      dataUrl = uploadedPreview;
    }

    const sig = {
      id: crypto.randomUUID(),
      label: signerName.trim() || 'Signature',
      mode: tab,
      dataUrl,
      showMetadataBadge: showTimestamp,
      createdAt: new Date().toISOString(),
    };
    saveSignatureToVault(sig);

    if (placeImmediately) {
      setActiveSignatureToPlace(sig);
      setActiveModal(null);
      pushToast(
        lang === 'vi'
          ? 'Nhấp vào vị trí trên trang PDF để đóng chữ ký'
          : 'Click on the PDF page to place your signature',
        'cyan'
      );
    } else {
      pushToast(t.notifications.savedSuccess, 'emerald');
    }
  };

  const handleP12FileUpload = async (file: File) => {
    const bytes = new Uint8Array(await file.arrayBuffer());
    setP12Bytes(bytes);
    setP12Name(file.name);
    setCertInfo(null);
    setCertError('');
    if (p12Password) {
      try {
        const parsed = await parsePkcs12CertificateAsync(bytes, p12Password);
        setCertInfo(parsed);
      } catch {
        // Wait for user to type correct passphrase
      }
    }
  };

  const handleUnlockP12 = async () => {
    if (!p12Bytes) return;
    setSigningBusy(true);
    try {
      const parsed = await parsePkcs12CertificateAsync(p12Bytes, p12Password);
      setCertInfo(parsed);
      setCertError('');
    } catch (err) {
      setCertInfo(null);
      setCertError(
        err instanceof Error
          ? err.message
          : lang === 'vi'
          ? 'Sai mật khẩu hoặc tệp .p12/.pfx không hợp lệ'
          : 'Invalid passphrase or corrupted .p12/.pfx file'
      );
    } finally {
      setSigningBusy(false);
    }
  };

  const handleGenerateSelfSignedP12 = async () => {
    const pwd = genPass.trim();
    if (pwd.length < 6) {
      setCertError(
        lang === 'vi'
          ? 'Vui lòng nhập mật khẩu bảo vệ tệp .p12 tối thiểu 6 ký tự.'
          : 'Please enter a .p12 passphrase of at least 6 characters.'
      );
      return;
    }
    setSigningBusy(true);
    setCertError('');
    await new Promise((r) => setTimeout(r, 15));
    try {
      const { p12Bytes: generated, info } = await generateSelfSignedPkcs12Async({
        commonName: signerName.trim() || 'MinPDF Signer',
        organization: genOrg.trim() || 'MinPDF Studio',
        algorithm: genAlgorithm,
        password: pwd,
        validityDays: 730,
      });
      setP12Bytes(generated);
      setP12Name(`${(signerName.trim() || 'signer').replace(/\s+/g, '_')}.p12`);
      setP12Password(pwd);
      setCertInfo(info);
      const algoLabel = info.algorithm || (genAlgorithm === 'ecdsaP256' ? 'ECDSA-P256' : 'RSA-2048');
      pushToast(
        lang === 'vi'
          ? `Đã khởi tạo chứng thư X.509 ${algoLabel} (.p12) thành công`
          : `Generated X.509 ${algoLabel} (.p12) certificate`,
        'emerald'
      );
    } catch (err) {
      setCertError(err instanceof Error ? err.message : String(err));
    } finally {
      setSigningBusy(false);
    }
  };

  const handleDownloadGeneratedP12 = async () => {
    if (!p12Bytes) return;
    try {
      const saved = await getPlatformBridge().saveBinaryFile(
        p12Name || 'minpdf_certificate.p12',
        p12Bytes,
        'application/x-pkcs12'
      );
      if (saved) pushToast(t.notifications.savedSuccess, 'emerald');
    } catch (err) {
      pushToast(err instanceof Error ? err.message : String(err), 'rose');
    }
  };

  const handleSignPdfCryptographically = async () => {
    if (!activeTab || !p12Bytes || !certInfo) return;
    setSigningBusy(true);
    try {
      const preparedBytes = activeTab.isDirty
        ? await serializeEditedPdf(activeTab.bytes, activeTab.edits, {
            password: activeTab.password,
            useObjectStreams: false,
          })
        : activeTab.bytes;

      const signedBytes = await signPdfWithPkcs12(preparedBytes, {
        p12Bytes,
        p12Password,
        subFilter,
        reason: signReason,
        location: signLocation,
        contactInfo: signContact || undefined,
        pageNumber: activeTab.currentPage,
        visualRect: includeVisualSeal
          ? { x: 0.62, y: 0.82, width: 0.33, height: 0.095 }
          : undefined,
        pdfPassword: activeTab.password,
      });

      const outName = activeTab.name.replace(/\.pdf$/i, '') + '_signed.pdf';
      const saveRes = await getPlatformBridge().savePdfAs(outName, signedBytes);
      if (saveRes.success) {
        await openPdfSourceAsTab(
          {
            name: saveRes.fileName || outName,
            filePath: saveRes.filePath,
            fileHandle: saveRes.fileHandle,
            bytes: signedBytes,
            lastModified: Date.now(),
          },
          activeTab.password
        );
        pushToast(
          lang === 'vi'
            ? `Đã ký số mật mã (${subFilter === 'ETSI.CAdES.detached' ? 'PAdES-B-B' : 'PKCS#7'}) thành công`
            : `PDF digitally signed (${subFilter === 'ETSI.CAdES.detached' ? 'PAdES-B-B' : 'PKCS#7'})`,
          'emerald'
        );
        setActiveModal(null);
      }
    } catch (err) {
      setCertError(err instanceof Error ? err.message : String(err));
      pushToast(String(err), 'rose');
    } finally {
      setSigningBusy(false);
    }
  };

  return (
    <GlassModalShell
      open={activeModal === 'signature'}
      onClose={() => setActiveModal(null)}
      ariaLabel={t.signature.title}
      maxWidthClass="max-w-4xl"
      containerClassName="max-h-[88vh] rounded-[26px] flex flex-col"
    >
        <div className="px-5 py-4 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-3">
            <div className="w-9 h-9 rounded-xl bg-white/[0.045] border border-white/[0.09] flex items-center justify-center">
              <PenTool className="w-4 h-4 text-[var(--accent-primary)]" />
            </div>
            <h2 className="text-sm font-semibold text-[#F8FAFC]">{t.signature.title}</h2>
          </div>
          <button
            onClick={() => setActiveModal(null)}
            className="glass-ghost-btn w-8 h-8 rounded-xl"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="flex-1 overflow-y-auto p-6 grid grid-cols-1 md:grid-cols-12 gap-5">
          {/* Left: Creator / PKCS#7 PAdES Studio */}
          <div className="md:col-span-7 space-y-4">
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                data-active={tab === 'draw'}
                onClick={() => setTab('draw')}
                className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
              >
                <PenTool className="w-3.5 h-3.5" />
                <span>{t.signature.drawTab}</span>
              </button>
              <button
                data-active={tab === 'type'}
                onClick={() => setTab('type')}
                className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
              >
                <Type className="w-3.5 h-3.5" />
                <span>{t.signature.typeTab}</span>
              </button>
              <button
                data-active={tab === 'image'}
                onClick={() => setTab('image')}
                className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs"
              >
                <ImagePlus className="w-3.5 h-3.5" />
                <span>{t.signature.imageTab}</span>
              </button>
              <button
                data-active={tab === 'pkcs7'}
                onClick={() => setTab('pkcs7')}
                className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs border-[var(--border-accent)]"
              >
                <ShieldCheck className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                <span>PKCS#7 / PAdES (.p12)</span>
              </button>
            </div>

            {tab !== 'pkcs7' ? (
              <>
                <div className="flex items-center justify-between gap-3">
                  <input
                    value={signerName}
                    onChange={(e) => setSignerName(e.target.value)}
                    placeholder={t.signature.signerName}
                    className="glass-well flex-1 rounded-xl px-3 py-2 text-xs text-[#E2E8F0] focus:outline-none"
                  />
                  <div className="flex items-center gap-1.5">
                    {INK_COLORS.map((c) => (
                      <button
                        key={c}
                        onClick={() => setInkColor(c)}
                        className={`w-6 h-6 rounded-full border ${
                          inkColor === c ? 'ring-2 ring-[var(--accent-primary)] border-white' : 'border-white/30'
                        }`}
                        style={{ backgroundColor: c }}
                      />
                    ))}
                  </div>
                </div>

                <label className="flex items-center gap-2 text-xs text-[#CBD5E1] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={showTimestamp}
                    onChange={(e) => setShowTimestamp(e.target.checked)}
                    className="accent-[var(--accent-primary)]"
                  />
                  <span>{t.signature.showTimestamp}</span>
                </label>

                {tab === 'draw' && (
                  <div className="space-y-2">
                    <div className="relative rounded-2xl overflow-hidden bg-slate-50 border border-[var(--border-accent)]">
                      <canvas
                        ref={canvasRef}
                        width={540}
                        height={190}
                        onPointerDown={handlePadDown}
                        onPointerMove={handlePadMove}
                        onPointerUp={handlePadUp}
                        className="w-full h-44 touch-none cursor-crosshair block"
                      />
                      <div className="absolute bottom-4 left-6 right-6 border-b border-dashed border-slate-300 pointer-events-none" />
                    </div>
                    <button onClick={clearPad} className="glass-pill-btn px-3 py-1 rounded-xl text-xs">
                      <Eraser className="w-3.5 h-3.5" />
                      <span>{t.signature.clearPad}</span>
                    </button>
                  </div>
                )}

                {tab === 'type' && (
                  <div className="space-y-3">
                    <input
                      value={typedText}
                      onChange={(e) => setTypedText(e.target.value)}
                      className="glass-well w-full rounded-xl px-3 py-2 text-xs text-[#E2E8F0] focus:outline-none"
                    />
                    <FontPicker
                      variant="panel"
                      showBuiltinQuickButtons={false}
                      value={typedFont}
                      onChange={(ff) => {
                        setTypedFont(ff);
                        if (ff !== '__signature_script__') {
                          void ensureFontLoadedForDisplay(ff);
                        }
                      }}
                      extraBuiltinOptions={[
                        {
                          value: '__signature_script__',
                          label: lang === 'vi' ? 'Chữ ký tay mặc định (Script)' : 'Default Script',
                          cssFamily: '"Dancing Script", "Brush Script MT", Georgia, cursive',
                        },
                      ]}
                    />
                    <div
                      className="rounded-2xl bg-slate-50 h-36 flex items-center justify-center px-4 text-4xl font-bold select-none"
                      style={{
                        color: inkColor,
                        fontFamily: resolveSignatureFontCss(typedFont),
                      }}
                    >
                      {typedText || signerName}
                    </div>
                  </div>
                )}

                {tab === 'image' && (
                  <div className="space-y-3">
                    <label className="flex items-center gap-2 text-xs text-[#CBD5E1] cursor-pointer">
                      <input
                        type="checkbox"
                        checked={removeBg}
                        onChange={(e) => setRemoveBg(e.target.checked)}
                        className="accent-[var(--accent-primary)]"
                      />
                      <span>{t.signature.removeWhiteBg}</span>
                    </label>
                    <label className="glass-well rounded-2xl h-36 border border-dashed border-[var(--border-accent)] flex flex-col items-center justify-center cursor-pointer overflow-hidden p-3">
                      {uploadedPreview ? (
                        <img
                          src={uploadedPreview}
                          alt="Signature preview"
                          className="max-h-28 object-contain bg-white/90 rounded-lg p-2"
                        />
                      ) : (
                        <span className="text-xs text-[#94A3B8]">
                          {lang === 'vi'
                            ? 'Chọn ảnh chữ ký chụp trên giấy trắng (PNG/JPG)'
                            : 'Select photographed signature image (PNG/JPG)'}
                        </span>
                      )}
                      <input
                        type="file"
                        accept="image/*"
                        className="hidden"
                        onChange={(e) => {
                          const f = e.target.files?.[0];
                          if (f) handleImageFile(f);
                        }}
                      />
                    </label>
                  </div>
                )}

                <div className="flex items-center gap-2 pt-1">
                  <button
                    onClick={() => handleSaveAndPlace(true)}
                    className="glass-cta-btn px-4 py-2 rounded-2xl text-xs"
                  >
                    <Check className="w-3.5 h-3.5" />
                    <span>{t.signature.useSignature}</span>
                  </button>
                  <button
                    onClick={() => handleSaveAndPlace(false)}
                    className="glass-pill-btn px-4 py-2 rounded-2xl text-xs"
                  >
                    <span>{t.signature.saveToVault}</span>
                  </button>
                </div>
              </>
            ) : (
              /* PKCS#7 / PAdES-B-B X.509 Cryptographic Signing Tab */
              <div className="space-y-3.5">
                <div className="glass-well rounded-2xl p-3.5 space-y-2.5">
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-xs font-semibold text-[var(--accent-primary)] flex items-center gap-1.5">
                      <FileKey2 className="w-4 h-4" />
                      <span>
                        {lang === 'vi'
                          ? 'Chứng thư số X.509 (.p12 / .pfx)'
                          : 'X.509 Digital Certificate (.p12 / .pfx)'}
                      </span>
                    </span>
                    <label className="glass-pill-btn px-2.5 py-1 rounded-xl text-[11px] cursor-pointer">
                      <span>{p12Name || (lang === 'vi' ? 'Tải tệp .p12/.pfx' : 'Load .p12/.pfx')}</span>
                      <input
                        type="file"
                        accept=".p12,.pfx,application/x-pkcs12"
                        className="hidden"
                        onChange={(e) => {
                          const f = e.target.files?.[0];
                          if (f) handleP12FileUpload(f);
                        }}
                      />
                    </label>
                  </div>

                  {p12Bytes && (
                    <div className="flex items-center gap-2">
                      <div className="glass-well flex-1 rounded-xl px-2.5 py-1.5 flex items-center gap-1.5">
                        <KeyRound className="w-3.5 h-3.5 text-[var(--accent-primary)]" />
                        <input
                          type="password"
                          value={p12Password}
                          onChange={(e) => setP12Password(e.target.value)}
                          placeholder={
                            lang === 'vi' ? 'Mật khẩu tệp .p12...' : 'Certificate passphrase...'
                          }
                          className="w-full bg-transparent text-xs text-[#E2E8F0] focus:outline-none"
                        />
                      </div>
                      <button
                        onClick={handleUnlockP12}
                        className="glass-pill-btn px-3 py-1.5 rounded-xl text-xs text-[var(--accent-primary)]"
                      >
                        {t.app.unlock}
                      </button>
                      <button
                        onClick={handleDownloadGeneratedP12}
                        title={lang === 'vi' ? 'Tải lưu bản sao .p12' : 'Download .p12 backup'}
                        className="glass-pill-btn w-8 h-8 rounded-xl"
                      >
                        <Download className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  )}

                  {/* Quick Self-Signed X.509 Generator (Pure Rust ECDSA-P256 / RSA-2048 on Desktop) */}
                  <div className="pt-2 border-t border-white/10 space-y-2">
                    <div className="flex items-center justify-between gap-2 text-[11px] text-[#94A3B8]">
                      <span>
                        {lang === 'vi'
                          ? 'Hoặc tạo mới chứng thư X.509 tự ký (Self-Signed .p12):'
                          : 'Or generate a new X.509 Self-Signed .p12 certificate:'}
                      </span>
                      <span className="font-mono text-[10px] text-[var(--accent-primary)]">
                        {getPlatformBridge().isDesktop ? 'Rust CMS' : 'Web RSA'}
                      </span>
                    </div>
                    <div className="grid grid-cols-3 gap-1.5">
                      <input
                        value={signerName}
                        onChange={(e) => setSignerName(e.target.value)}
                        placeholder="Common Name (CN)"
                        className="glass-well rounded-xl px-2.5 py-1.5 text-[11px] text-[#E2E8F0] focus:outline-none"
                      />
                      <input
                        value={genOrg}
                        onChange={(e) => setGenOrg(e.target.value)}
                        placeholder="Organization (O)"
                        className="glass-well rounded-xl px-2.5 py-1.5 text-[11px] text-[#E2E8F0] focus:outline-none"
                      />
                      <input
                        type="password"
                        value={genPass}
                        onChange={(e) => setGenPass(e.target.value)}
                        placeholder="Passphrase"
                        className="glass-well rounded-xl px-2.5 py-1.5 text-[11px] text-[#E2E8F0] focus:outline-none"
                      />
                    </div>
                    <div className="grid grid-cols-2 gap-1.5">
                      <button
                        type="button"
                        disabled={!getPlatformBridge().isDesktop || signingBusy}
                        data-active={genAlgorithm === 'ecdsaP256'}
                        onClick={() => setGenAlgorithm('ecdsaP256')}
                        title={
                          getPlatformBridge().isDesktop
                            ? 'Pure-Rust ECDSA P-256 (fast, compact)'
                            : lang === 'vi'
                            ? 'ECDSA P-256 khả dụng trên MinPDF Desktop (Rust)'
                            : 'ECDSA P-256 requires MinPDF Desktop (Rust)'
                        }
                        className="glass-pill-btn py-1 rounded-xl text-[11px]"
                      >
                        ECDSA P-256 (Rust)
                      </button>
                      <button
                        type="button"
                        disabled={signingBusy}
                        data-active={genAlgorithm === 'rsa2048'}
                        onClick={() => setGenAlgorithm('rsa2048')}
                        className="glass-pill-btn py-1 rounded-xl text-[11px]"
                      >
                        RSA-2048
                      </button>
                    </div>
                    <button
                      disabled={signingBusy}
                      onClick={() => void handleGenerateSelfSignedP12()}
                      className="glass-pill-btn w-full py-1.5 rounded-xl text-xs text-[var(--accent-primary)]"
                    >
                      <Sparkles className="w-3.5 h-3.5" />
                      <span>
                        {signingBusy
                          ? '...'
                          : lang === 'vi'
                          ? `Khởi tạo chứng thư X.509 ${
                              genAlgorithm === 'ecdsaP256' ? 'ECDSA P-256' : 'RSA-2048'
                            } (.p12)`
                          : `Generate ${
                              genAlgorithm === 'ecdsaP256' ? 'ECDSA P-256' : 'RSA-2048'
                            } X.509 Certificate (.p12)`}
                      </span>
                    </button>
                  </div>

                  {certError && <p className="text-xs text-rose-400">{certError}</p>}

                  {certInfo && (
                    <div className="rounded-xl bg-emerald-500/10 border border-emerald-400/35 p-2.5 text-[11px] space-y-0.5 text-emerald-200">
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-semibold truncate">Subject: {certInfo.subjectName}</span>
                        {certInfo.algorithm && (
                          <span className="px-1.5 py-0.5 rounded bg-[var(--surface-card)] border border-[var(--border-hairline)] font-mono text-[10px] text-[var(--accent-primary)] shrink-0">
                            {certInfo.algorithm}
                            {certInfo.chainLength && certInfo.chainLength > 1
                              ? ` • ${certInfo.chainLength} certs`
                              : ''}
                          </span>
                        )}
                      </div>
                      <div className="opacity-85">Issuer: {certInfo.issuerName}</div>
                      <div className="font-mono text-[10px] opacity-75 truncate">
                        SHA-256: {certInfo.sha256Fingerprint}
                      </div>
                    </div>
                  )}
                </div>

                {/* Signing Standard & Metadata */}
                <div className="grid grid-cols-2 gap-2">
                  <button
                    data-active={subFilter === 'ETSI.CAdES.detached'}
                    onClick={() => setSubFilter('ETSI.CAdES.detached')}
                    className="glass-pill-btn py-1.5 rounded-xl text-xs"
                  >
                    PAdES-B-B (ETSI.CAdES)
                  </button>
                  <button
                    data-active={subFilter === 'adbe.pkcs7.detached'}
                    onClick={() => setSubFilter('adbe.pkcs7.detached')}
                    className="glass-pill-btn py-1.5 rounded-xl text-xs"
                  >
                    PKCS#7 (adbe.pkcs7)
                  </button>
                </div>

                <div className="grid grid-cols-2 gap-2">
                  <input
                    value={signReason}
                    onChange={(e) => setSignReason(e.target.value)}
                    placeholder={lang === 'vi' ? 'Lý do ký (Reason)' : 'Reason'}
                    className="glass-well rounded-xl px-3 py-1.5 text-xs text-[#E2E8F0] focus:outline-none"
                  />
                  <input
                    value={signLocation}
                    onChange={(e) => setSignLocation(e.target.value)}
                    placeholder={lang === 'vi' ? 'Địa điểm (Location)' : 'Location'}
                    className="glass-well rounded-xl px-3 py-1.5 text-xs text-[#E2E8F0] focus:outline-none"
                  />
                </div>
                <input
                  value={signContact}
                  onChange={(e) => setSignContact(e.target.value)}
                  placeholder={lang === 'vi' ? 'Liên hệ (Email / SĐT — tùy chọn)' : 'Contact info (optional)'}
                  className="glass-well w-full rounded-xl px-3 py-1.5 text-xs text-[#E2E8F0] focus:outline-none"
                />

                <label className="flex items-center gap-2 text-xs text-[#CBD5E1] cursor-pointer">
                  <input
                    type="checkbox"
                    checked={includeVisualSeal}
                    onChange={(e) => setIncludeVisualSeal(e.target.checked)}
                    className="accent-[var(--accent-primary)]"
                  />
                  <span>
                    {lang === 'vi'
                      ? `Đóng dấu hiển thị chữ ký số lên trang ${activeTab?.currentPage || 1}`
                      : `Stamp visible cryptographic seal on page ${activeTab?.currentPage || 1}`}
                  </span>
                </label>

                <button
                  disabled={!activeTab || !certInfo || signingBusy}
                  onClick={handleSignPdfCryptographically}
                  className="glass-cta-btn w-full py-2.5 rounded-2xl text-xs"
                >
                  <ShieldCheck className="w-4 h-4" />
                  <span>
                    {signingBusy
                      ? '...'
                      : lang === 'vi'
                      ? 'Ký Số Mật Mã & Lưu Tệp PDF'
                      : 'Digitally Sign & Save PDF'}
                  </span>
                </button>
              </div>
            )}
          </div>

          {/* Right: Local Signature Vault */}
          <div className="md:col-span-5 glass-well rounded-2xl p-4 flex flex-col">
            <h3 className="text-xs font-semibold uppercase tracking-wider text-[#94A3B8] mb-3">
              {t.signature.savedVault} ({savedSignatures.length})
            </h3>
            <div className="flex-1 overflow-y-auto space-y-2.5 max-h-80">
              {savedSignatures.length === 0 ? (
                <p className="text-xs text-[#64748B] text-center py-10">{t.signature.emptyVault}</p>
              ) : (
                savedSignatures.map((sig) => (
                  <div
                    key={sig.id}
                    className="rounded-xl bg-[var(--surface-card)] border border-[var(--border-hairline)] p-2.5 space-y-2"
                  >
                    <div className="bg-slate-50 rounded-lg p-1.5 h-16 flex items-center justify-center">
                      <img src={sig.dataUrl} alt={sig.label} className="max-h-12 object-contain" />
                    </div>
                    <div className="flex items-center justify-between gap-2">
                      <span className="text-xs text-[#E2E8F0] truncate">{sig.label}</span>
                      <div className="flex items-center gap-1">
                        <button
                          onClick={() => {
                            setActiveSignatureToPlace({
                              ...sig,
                              showMetadataBadge: showTimestamp,
                            });
                            setActiveModal(null);
                            pushToast(
                              lang === 'vi'
                                ? 'Nhấp vào vị trí trên trang PDF để đóng chữ ký'
                                : 'Click on the PDF page to place signature',
                              'cyan'
                            );
                          }}
                          className="glass-cta-btn px-2.5 py-1 rounded-lg text-[10px]"
                        >
                          {t.signature.useSignature}
                        </button>
                        <button
                          onClick={() => deleteSignatureFromVault(sig.id)}
                          className="glass-pill-btn w-6 h-6 rounded-lg text-rose-400"
                        >
                          <Trash2 className="w-3 h-3" />
                        </button>
                      </div>
                    </div>
                  </div>
                ))
              )}
            </div>
          </div>
        </div>
    </GlassModalShell>
  );
};
