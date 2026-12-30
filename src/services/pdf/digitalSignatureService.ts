import forge from 'node-forge';
import {
  PDFArray,
  PDFDict,
  PDFDocument,
  PDFHexString,
  PDFName,
  PDFNumber,
  PDFString,
  rgb,
} from '@cantoo/pdf-lib';
import type {
  DigitalSignatureVerification,
  NormalizedRect,
  SignatureVerificationStatus,
} from '@/types/pdf';
import {
  getPlatformBridge,
  type NativeCertInfoDto,
  type SigningKeyAlgorithm,
} from '@/services/platform/platformBridge';
import {
  loadUnicodeFonts,
  normRectToRawPdf,
  normRectToVisualPdf,
  stripStaleEncryptionState,
  withVisualSpace,
} from './pdfSerializer';

const SIGNATURE_HEX_PLACEHOLDER_LEN = 16384; // 8192 bytes DER capacity (RSA-4096 + chain + PAdES ESSCertIDv2)
const BYTERANGE_PLACEHOLDER_NUM = 9999999999; // 10 digits max per offset (~10 GB PDF)
const OID_SIGNING_CERTIFICATE_V2 = '1.2.840.113549.1.9.16.2.47';
const OID_SHA256 = '2.16.840.1.101.3.4.2.1';

export interface ParsedPkcs12Certificate {
  privateKey?: forge.pki.rsa.PrivateKey;
  certificate?: forge.pki.Certificate;
  certChain?: forge.pki.Certificate[];
  subjectName: string;
  issuerName: string;
  serialNumber: string;
  validFrom: string;
  validTo: string;
  sha256Fingerprint: string;
  algorithm?: string;
  isSelfSigned?: boolean;
  chainLength?: number;
}

export interface PdfDigitalSignOptions {
  p12Bytes: Uint8Array;
  p12Password: string;
  subFilter?: 'ETSI.CAdES.detached' | 'adbe.pkcs7.detached';
  reason?: string;
  location?: string;
  contactInfo?: string;
  fieldName?: string;
  pageNumber?: number; // 1-based
  visualRect?: NormalizedRect;
  pdfPassword?: string;
}

function uint8ToBinaryString(bytes: Uint8Array): string {
  const chunks: string[] = [];
  const step = 0x8000;
  for (let i = 0; i < bytes.length; i += step) {
    chunks.push(String.fromCharCode(...bytes.subarray(i, i + step)));
  }
  return chunks.join('');
}

function binaryStringToUint8(str: string): Uint8Array {
  const out = new Uint8Array(str.length);
  for (let i = 0; i < str.length; i++) {
    out[i] = str.charCodeAt(i) & 0xff;
  }
  return out;
}

function base64ToUint8(base64: string): Uint8Array {
  const binary = atob(base64);
  return binaryStringToUint8(binary);
}

const ASN1_UTF8_TAG = forge.asn1.Type.UTF8 as unknown as forge.asn1.Class;

function decodeForgeAttrValue(attr: forge.pki.CertificateField): string {
  const raw = String(attr.value ?? '');
  if (attr.valueTagClass === ASN1_UTF8_TAG) {
    try {
      return forge.util.decodeUtf8(raw);
    } catch {
      return raw;
    }
  }
  return raw;
}

function formatDistinguishedName(attrs: forge.pki.CertificateField[]): string {
  const cnAttr = attrs.find((a) => a.shortName === 'CN' || a.name === 'commonName');
  const oAttr = attrs.find((a) => a.shortName === 'O' || a.name === 'organizationName');
  const cn = cnAttr ? decodeForgeAttrValue(cnAttr) : '';
  const o = oAttr ? decodeForgeAttrValue(oAttr) : '';
  if (cn && o && cn !== o) return `${cn} (${o})`;
  if (cn) return cn;
  return (
    attrs.map((a) => `${a.shortName || a.name}=${decodeForgeAttrValue(a)}`).join(', ') ||
    'Unknown'
  );
}

function computeCertSha256(cert: forge.pki.Certificate): { rawDigest: string; hexFormatted: string } {
  const certDer = forge.asn1.toDer(forge.pki.certificateToAsn1(cert)).getBytes();
  const md = forge.md.sha256.create();
  md.update(certDer, 'raw');
  const rawDigest = md.digest().getBytes();
  const hex = forge.util.bytesToHex(rawDigest).toUpperCase();
  const hexFormatted = hex.match(/.{2}/g)?.join(':') || hex;
  return { rawDigest, hexFormatted };
}

function formatPdfDate(date: Date): string {
  const pad = (n: number) => String(n).padStart(2, '0');
  return `D:${date.getUTCFullYear()}${pad(date.getUTCMonth() + 1)}${pad(date.getUTCDate())}${pad(
    date.getUTCHours()
  )}${pad(date.getUTCMinutes())}${pad(date.getUTCSeconds())}+00'00'`;
}

function parsePdfDate(raw?: string): string | undefined {
  if (!raw) return undefined;
  const m = raw.match(/D:(\d{4})(\d{2})(\d{2})(\d{2})(\d{2})(\d{2})/);
  if (!m) return raw;
  return `${m[1]}-${m[2]}-${m[3]} ${m[4]}:${m[5]}:${m[6]} UTC`;
}

/**
 * Parses a password-protected PKCS#12 (.p12 / .pfx) bundle and extracts the signing key,
 * leaf X.509 certificate, and intermediate certificate chain.
 */
export function parsePkcs12Certificate(
  p12Bytes: Uint8Array,
  password: string
): ParsedPkcs12Certificate {
  const binary = uint8ToBinaryString(p12Bytes);
  const asn1 = forge.asn1.fromDer(forge.util.createBuffer(binary, 'raw'));
  const p12 = forge.pkcs12.pkcs12FromAsn1(asn1, false, password);

  const keyBags = [
    ...(p12.getBags({ bagType: forge.pki.oids.pkcs8ShroudedKeyBag })[
      forge.pki.oids.pkcs8ShroudedKeyBag
    ] || []),
    ...(p12.getBags({ bagType: forge.pki.oids.keyBag })[forge.pki.oids.keyBag] || []),
  ];
  const certBags =
    p12.getBags({ bagType: forge.pki.oids.certBag })[forge.pki.oids.certBag] || [];

  const keyBag = keyBags.find((b) => b.key);
  if (!keyBag?.key) {
    throw new Error('No private key found inside PKCS#12 (.p12/.pfx) bundle.');
  }

  const allCerts = certBags.map((b) => b.cert).filter((c): c is forge.pki.Certificate => Boolean(c));
  if (allCerts.length === 0) {
    throw new Error('No X.509 certificate found inside PKCS#12 (.p12/.pfx) bundle.');
  }

  const privateKey = keyBag.key as forge.pki.rsa.PrivateKey;
  // Match leaf certificate whose RSA modulus `n` matches the private key (or fallback to first cert)
  const leafCert =
    allCerts.find((c) => {
      const pub = c.publicKey as forge.pki.rsa.PublicKey;
      return pub?.n && privateKey?.n && pub.n.compareTo(privateKey.n) === 0;
    }) || allCerts[0];

  const { hexFormatted } = computeCertSha256(leafCert);
  const subjectName = formatDistinguishedName(leafCert.subject.attributes);
  const issuerName = formatDistinguishedName(leafCert.issuer.attributes);

  return {
    privateKey,
    certificate: leafCert,
    certChain: allCerts,
    subjectName,
    issuerName,
    serialNumber: leafCert.serialNumber,
    validFrom: leafCert.validity.notBefore.toISOString(),
    validTo: leafCert.validity.notAfter.toISOString(),
    sha256Fingerprint: hexFormatted,
    algorithm: 'RSA-2048',
    isSelfSigned: subjectName === issuerName,
    chainLength: allCerts.length,
  };
}

function mapNativeCertInfo(dto: NativeCertInfoDto): ParsedPkcs12Certificate {
  return {
    subjectName: dto.subjectName,
    issuerName: dto.issuerName,
    serialNumber: dto.serialNumber,
    validFrom: dto.validFrom,
    validTo: dto.validTo,
    sha256Fingerprint: dto.sha256Fingerprint,
    algorithm: dto.algorithm,
    isSelfSigned: dto.isSelfSigned,
    chainLength: dto.chainLength,
  };
}

/**
 * Parses a PKCS#12 (.p12/.pfx) certificate bundle.
 * On Desktop, delegates to pure-Rust `minpdf-core` (`parse_pkcs12_native`) supporting both
 * RSA and ECDSA-P256 certificates without exposing private keys to JavaScript.
 * On Web/PWA, falls back to `node-forge` RSA parsing.
 */
export async function parsePkcs12CertificateAsync(
  p12Bytes: Uint8Array,
  password: string
): Promise<ParsedPkcs12Certificate> {
  const bridge = getPlatformBridge();
  if (bridge.isDesktop) {
    const info = await bridge.parsePkcs12Native(p12Bytes, password);
    if (info) return mapNativeCertInfo(info);
  }
  return parsePkcs12Certificate(p12Bytes, password);
}

/**
 * Generates a real 2048-bit RSA X.509v3 self-signed certificate packaged as an encrypted PKCS#12 (.p12)
 * for immediate PAdES/PKCS#7 signing and testing.
 */
export function generateSelfSignedPkcs12(opts: {
  commonName: string;
  organization?: string;
  country?: string;
  email?: string;
  validityDays?: number;
  password: string;
}): { p12Bytes: Uint8Array; info: ParsedPkcs12Certificate } {
  const keys = forge.pki.rsa.generateKeyPair({ bits: 2048, e: 0x10001 });
  const cert = forge.pki.createCertificate();
  cert.publicKey = keys.publicKey;
  cert.serialNumber = forge.util.bytesToHex(forge.random.getBytesSync(12));

  const now = new Date();
  cert.validity.notBefore = new Date(now.getTime() - 60_000);
  cert.validity.notAfter = new Date(now.getTime() + (opts.validityDays || 365) * 86_400_000);

  const commonName = opts.commonName.trim() || 'MinPDF Signer';
  const organization = opts.organization?.trim() || 'MinPDF Studio';
  const attrs: forge.pki.CertificateField[] = [
    { name: 'commonName', value: commonName, valueTagClass: ASN1_UTF8_TAG },
    { name: 'organizationName', value: organization, valueTagClass: ASN1_UTF8_TAG },
    { name: 'countryName', value: (opts.country?.trim() || 'VN').slice(0, 2).toUpperCase() },
  ];
  if (opts.email?.trim()) {
    attrs.push({ name: 'emailAddress', value: opts.email.trim() });
  }
  cert.setSubject(attrs);
  cert.setIssuer(attrs);
  cert.setExtensions([
    { name: 'basicConstraints', cA: false },
    {
      name: 'keyUsage',
      digitalSignature: true,
      nonRepudiation: true,
    },
    { name: 'subjectKeyIdentifier' },
  ]);

  cert.sign(keys.privateKey, forge.md.sha256.create());

  const asciiFriendlyName =
    commonName
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .replace(/đ/g, 'd')
      .replace(/Đ/g, 'D')
      .replace(/[^\x20-\x7E]/g, '')
      .trim() || 'MinPDF Signer';

  const p12Asn1 = forge.pkcs12.toPkcs12Asn1(keys.privateKey, [cert], opts.password, {
    algorithm: '3des',
    friendlyName: asciiFriendlyName,
  });
  const derBytes = forge.asn1.toDer(p12Asn1).getBytes();
  const p12Bytes = binaryStringToUint8(derBytes);
  const info = parsePkcs12Certificate(p12Bytes, opts.password);
  return { p12Bytes, info };
}

/**
 * Generates a self-signed X.509v3 certificate packaged as PKCS#12 (.p12).
 * On Desktop, uses pure-Rust `minpdf-core` (`generate_pkcs12_native`) supporting both
 * ECDSA-P256 and RSA-2048. On Web/PWA, uses `node-forge` RSA-2048.
 */
export async function generateSelfSignedPkcs12Async(opts: {
  commonName: string;
  organization?: string;
  country?: string;
  email?: string;
  algorithm?: SigningKeyAlgorithm;
  validityDays?: number;
  password: string;
}): Promise<{ p12Bytes: Uint8Array; info: ParsedPkcs12Certificate }> {
  const bridge = getPlatformBridge();
  if (bridge.isDesktop) {
    const generated = await bridge.generatePkcs12Native({
      commonName: opts.commonName.trim() || 'MinPDF Signer',
      organization: opts.organization?.trim() || 'MinPDF Studio',
      algorithm: opts.algorithm || 'ecdsaP256',
      validityDays: opts.validityDays || 730,
      password: opts.password,
    });
    if (generated) {
      return {
        p12Bytes: base64ToUint8(generated.p12Base64),
        info: mapNativeCertInfo(generated.info),
      };
    }
  }
  return generateSelfSignedPkcs12(opts);
}

/**
 * Builds ETSI PAdES-B-B `signingCertificateV2` ASN.1 attribute value (RFC 5035 / ETSI EN 319 142-1):
 * SigningCertificateV2 ::= SEQUENCE { certs SEQUENCE OF ESSCertIDv2 }
 * ESSCertIDv2 ::= SEQUENCE { hashAlgorithm AlgorithmIdentifier DEFAULT sha256, certHash OCTET STRING }
 */
function buildSigningCertificateV2Asn1(cert: forge.pki.Certificate): forge.asn1.Asn1 {
  const { rawDigest } = computeCertSha256(cert);
  const sha256AlgId = forge.asn1.create(
    forge.asn1.Class.UNIVERSAL,
    forge.asn1.Type.SEQUENCE,
    true,
    [
      forge.asn1.create(
        forge.asn1.Class.UNIVERSAL,
        forge.asn1.Type.OID,
        false,
        forge.asn1.oidToDer(OID_SHA256).getBytes()
      ),
    ]
  );
  const essCertIdV2 = forge.asn1.create(
    forge.asn1.Class.UNIVERSAL,
    forge.asn1.Type.SEQUENCE,
    true,
    [
      sha256AlgId,
      forge.asn1.create(
        forge.asn1.Class.UNIVERSAL,
        forge.asn1.Type.OCTETSTRING,
        false,
        rawDigest
      ),
    ]
  );
  const certsSeq = forge.asn1.create(
    forge.asn1.Class.UNIVERSAL,
    forge.asn1.Type.SEQUENCE,
    true,
    [essCertIdV2]
  );
  return forge.asn1.create(forge.asn1.Class.UNIVERSAL, forge.asn1.Type.SEQUENCE, true, [certsSeq]);
}

function buildDetachedCmsDerHex(
  signedSlice: Uint8Array,
  parsed: ParsedPkcs12Certificate,
  subFilter: 'ETSI.CAdES.detached' | 'adbe.pkcs7.detached',
  signDate: Date
): string {
  if (!parsed.privateKey || !parsed.certificate) {
    throw new Error('JS CMS signing requires an RSA private key and X.509 certificate.');
  }
  const p7 = forge.pkcs7.createSignedData();
  p7.content = forge.util.createBuffer(uint8ToBinaryString(signedSlice), 'raw');

  for (const cert of parsed.certChain || [parsed.certificate]) {
    p7.addCertificate(cert);
  }

  const authAttrs: Array<{ type: string; value?: unknown }> = [
    {
      type: forge.pki.oids.contentType,
      value: forge.pki.oids.data,
    },
    {
      type: forge.pki.oids.messageDigest,
      // Auto-populated by node-forge during p7.sign()
    },
    {
      type: forge.pki.oids.signingTime,
      value: signDate as unknown as string,
    },
  ];

  if (subFilter === 'ETSI.CAdES.detached') {
    authAttrs.push({
      type: OID_SIGNING_CERTIFICATE_V2,
      value: buildSigningCertificateV2Asn1(parsed.certificate),
    });
  }

  p7.addSigner({
    key: parsed.privateKey,
    certificate: parsed.certificate,
    digestAlgorithm: forge.pki.oids.sha256,
    authenticatedAttributes: authAttrs as Parameters<typeof p7.addSigner>[0]['authenticatedAttributes'],
  });

  p7.sign({ detached: true });

  const derSig = forge.asn1.toDer(p7.toAsn1()).getBytes();
  return forge.util.bytesToHex(derSig).toUpperCase();
}

function findAsciiSequence(haystack: Uint8Array, needle: string, fromIndex = 0): number {
  const needleLen = needle.length;
  outer: for (let i = fromIndex; i <= haystack.length - needleLen; i++) {
    for (let j = 0; j < needleLen; j++) {
      if (haystack[i + j] !== needle.charCodeAt(j)) continue outer;
    }
    return i;
  }
  return -1;
}

/**
 * Signs a PDF document with a cryptographic PKCS#7 (`adbe.pkcs7.detached`) or PAdES-B-B
 * (`ETSI.CAdES.detached`) detached CMS signature using an X.509 `.p12`/`.pfx` certificate.
 *
 * On Tauri Desktop, performs a strict ISO 32000-1 incremental update via Rust `minpdf-core`
 * (`prepare_signature_native` + `finalize_signature_native`) so existing signatures remain
 * 100% intact across multi-signed documents.
 */
export async function signPdfWithPkcs12(
  pdfBytes: Uint8Array,
  options: PdfDigitalSignOptions
): Promise<Uint8Array> {
  const subFilter = options.subFilter || 'ETSI.CAdES.detached';
  const signDate = new Date();
  const bridge = getPlatformBridge();

  // Desktop fast-path: 100% pure-Rust PKCS#12 + CMS/PAdES-B-B + ISO 32000-1 incremental signing
  // Supports RSA-2048 and ECDSA-P256 directly in minpdf-core without touching node-forge!
  if (bridge.isDesktop && !options.pdfPassword) {
    try {
      const signedNative = await bridge.signPdfWithPkcs12Native(pdfBytes, options.p12Bytes, {
        p12Password: options.p12Password,
        reason: options.reason?.trim() || '',
        location: options.location?.trim() || '',
        contactInfo: options.contactInfo?.trim() || '',
        pageNumber: options.pageNumber || 1,
        visibleRect: options.visualRect
          ? [
              options.visualRect.x,
              options.visualRect.y,
              options.visualRect.width,
              options.visualRect.height,
            ]
          : undefined,
        signingTimePdf: formatPdfDate(signDate),
        subFilter,
      });
      if (signedNative) {
        return signedNative;
      }
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (!msg.includes('ENCRYPTED_PDF_SIGN')) {
        throw err;
      }
      // Fall through to pdf-lib rewrite when source PDF is encrypted
    }
  }

  const parsed = parsePkcs12Certificate(options.p12Bytes, options.p12Password);

  const doc = await PDFDocument.load(
    pdfBytes,
    options.pdfPassword ? { password: options.pdfPassword } : { ignoreEncryption: true }
  );
  stripStaleEncryptionState(doc);
  if (doc.getPageCount() === 0) {
    throw new Error('Cannot digitally sign a PDF with 0 pages.');
  }

  const targetPageIdx = Math.max(
    0,
    Math.min(doc.getPageCount() - 1, (options.pageNumber || 1) - 1)
  );
  const page = doc.getPage(targetPageIdx);

  // Optional visual cryptographic seal on the signed page (aligned in upright visual space)
  let widgetRawRect = { x: 0, y: 0, width: 0, height: 0 };
  if (options.visualRect) {
    widgetRawRect = normRectToRawPdf(options.visualRect, page);
    const fonts = await loadUnicodeFonts(doc);
    const safe = (s: string) =>
      fonts.unicodeSupported
        ? s
        : s
            .normalize('NFD')
            .replace(/[\u0300-\u036f]/g, '')
            .replace(/đ/g, 'd')
            .replace(/Đ/g, 'D')
            .replace(/[^\x20-\x7E]/g, ' ');

    withVisualSpace(page, (visW, visH) => {
      const box = normRectToVisualPdf(options.visualRect!, visW, visH);
      page.drawRectangle({
        x: box.x,
        y: box.y,
        width: box.width,
        height: box.height,
        color: rgb(0.99, 0.97, 0.94),
        borderColor: rgb(0.714, 0.443, 0.11),
        borderWidth: 1.2,
      });
      const title = safe(
        subFilter === 'ETSI.CAdES.detached' ? 'DIGITALLY SIGNED (PAdES-B-B)' : 'DIGITALLY SIGNED (PKCS#7)'
      );
      page.drawText(title, {
        x: box.x + 6,
        y: box.y + box.height - 12,
        size: 7.5,
        font: fonts.sansBold,
        color: rgb(0.62, 0.37, 0.08),
      });
      page.drawText(safe(`Signer: ${parsed.subjectName}`), {
        x: box.x + 6,
        y: box.y + box.height - 24,
        size: 8.5,
        font: fonts.sansBold,
        color: rgb(0.11, 0.1, 0.09),
      });
      const metaLine = safe(
        `${signDate.toISOString().replace('T', ' ').slice(0, 19)} UTC${
          options.reason ? ` • ${options.reason}` : ''
        }`
      );
      page.drawText(metaLine, {
        x: box.x + 6,
        y: box.y + Math.max(4, box.height - 36),
        size: 7,
        font: fonts.sans,
        color: rgb(0.35, 0.32, 0.29),
      });
    });
  }

  const ctx = doc.context;

  // 1. Build /Type /Sig value dictionary with exact placeholder ByteRange & Contents
  const placeholderHex = '0'.repeat(SIGNATURE_HEX_PLACEHOLDER_LEN);
  const byteRangeArr = PDFArray.withContext(ctx);
  byteRangeArr.push(PDFNumber.of(0));
  byteRangeArr.push(PDFNumber.of(BYTERANGE_PLACEHOLDER_NUM));
  byteRangeArr.push(PDFNumber.of(BYTERANGE_PLACEHOLDER_NUM));
  byteRangeArr.push(PDFNumber.of(BYTERANGE_PLACEHOLDER_NUM));

  const sigDict = PDFDict.withContext(ctx);
  sigDict.set(PDFName.of('Type'), PDFName.of('Sig'));
  sigDict.set(PDFName.of('Filter'), PDFName.of('Adobe.PPKLite'));
  sigDict.set(PDFName.of('SubFilter'), PDFName.of(subFilter));
  sigDict.set(PDFName.of('ByteRange'), byteRangeArr);
  sigDict.set(PDFName.of('Contents'), PDFHexString.of(placeholderHex));
  sigDict.set(PDFName.of('Name'), PDFString.of(parsed.subjectName));
  sigDict.set(PDFName.of('M'), PDFString.of(formatPdfDate(signDate)));
  if (options.reason?.trim()) {
    sigDict.set(PDFName.of('Reason'), PDFString.of(options.reason.trim()));
  }
  if (options.location?.trim()) {
    sigDict.set(PDFName.of('Location'), PDFString.of(options.location.trim()));
  }
  if (options.contactInfo?.trim()) {
    sigDict.set(PDFName.of('ContactInfo'), PDFString.of(options.contactInfo.trim()));
  }
  const sigRef = ctx.register(sigDict);

  // 2. Create Signature Widget Annotation & link into Page /Annots and Catalog /AcroForm
  const fieldName = options.fieldName || `MinPDF_Sig_${Date.now().toString(36)}`;
  const rectArr = PDFArray.withContext(ctx);
  rectArr.push(PDFNumber.of(widgetRawRect.x));
  rectArr.push(PDFNumber.of(widgetRawRect.y));
  rectArr.push(PDFNumber.of(widgetRawRect.x + widgetRawRect.width));
  rectArr.push(PDFNumber.of(widgetRawRect.y + widgetRawRect.height));

  const widgetDict = PDFDict.withContext(ctx);
  widgetDict.set(PDFName.of('Type'), PDFName.of('Annot'));
  widgetDict.set(PDFName.of('Subtype'), PDFName.of('Widget'));
  widgetDict.set(PDFName.of('FT'), PDFName.of('Sig'));
  widgetDict.set(PDFName.of('T'), PDFString.of(fieldName));
  widgetDict.set(PDFName.of('V'), sigRef);
  widgetDict.set(PDFName.of('P'), page.ref);
  widgetDict.set(PDFName.of('Rect'), rectArr);
  widgetDict.set(PDFName.of('F'), PDFNumber.of(132)); // Print | Locked
  const widgetRef = ctx.register(widgetDict);

  // Attach widget to page /Annots
  let annots = page.node.lookupMaybe(PDFName.of('Annots'), PDFArray);
  if (!annots) {
    annots = PDFArray.withContext(ctx);
    page.node.set(PDFName.of('Annots'), annots);
  }
  annots.push(widgetRef);

  // Attach signature field to Catalog /AcroForm with /SigFlags 3 (SignaturesExist | AppendOnly)
  let acroForm = doc.catalog.lookupMaybe(PDFName.of('AcroForm'), PDFDict);
  if (!acroForm) {
    acroForm = PDFDict.withContext(ctx);
    doc.catalog.set(PDFName.of('AcroForm'), acroForm);
  }
  let fields = acroForm.lookupMaybe(PDFName.of('Fields'), PDFArray);
  if (!fields) {
    fields = PDFArray.withContext(ctx);
    acroForm.set(PDFName.of('Fields'), fields);
  }
  fields.push(widgetRef);
  acroForm.set(PDFName.of('SigFlags'), PDFNumber.of(3));

  // Save with useObjectStreams: false so ByteRange & Contents are plain uncompressed PDF tokens
  const pdfWithPlaceholder = new Uint8Array(await doc.save({ useObjectStreams: false }));

  // 3. Locate the exact placeholder ByteRange & Contents offsets
  const byteRangeToken = `[ 0 ${BYTERANGE_PLACEHOLDER_NUM} ${BYTERANGE_PLACEHOLDER_NUM} ${BYTERANGE_PLACEHOLDER_NUM} ]`;
  const altByteRangeToken = `[0 ${BYTERANGE_PLACEHOLDER_NUM} ${BYTERANGE_PLACEHOLDER_NUM} ${BYTERANGE_PLACEHOLDER_NUM}]`;

  let brStart = findAsciiSequence(pdfWithPlaceholder, byteRangeToken);
  let brTokenLen = byteRangeToken.length;
  if (brStart === -1) {
    brStart = findAsciiSequence(pdfWithPlaceholder, altByteRangeToken);
    brTokenLen = altByteRangeToken.length;
  }
  if (brStart === -1) {
    throw new Error('Failed to locate /ByteRange placeholder in serialized PDF.');
  }

  const contentsMarker = `<${placeholderHex}>`;
  const contentsStart = findAsciiSequence(pdfWithPlaceholder, contentsMarker, Math.max(0, brStart - 4096));
  if (contentsStart === -1) {
    throw new Error('Failed to locate /Contents hex placeholder in serialized PDF.');
  }
  const contentsEnd = contentsStart + contentsMarker.length;

  // 4. Patch exact /ByteRange values in-place preserving byte length identically
  const actualByteRange = [0, contentsStart, contentsEnd, pdfWithPlaceholder.length - contentsEnd];
  const actualBrStr = `[ ${actualByteRange[0]} ${actualByteRange[1]} ${actualByteRange[2]} ${actualByteRange[3]} ]`;
  if (actualBrStr.length > brTokenLen) {
    throw new Error('Computed ByteRange string exceeded placeholder capacity.');
  }
  const paddedBrStr = actualBrStr.padEnd(brTokenLen, ' ');
  for (let i = 0; i < paddedBrStr.length; i++) {
    pdfWithPlaceholder[brStart + i] = paddedBrStr.charCodeAt(i);
  }

  // 5. Concatenate the two signed slices [0..contentsStart] + [contentsEnd..EOF]
  const signedLen = actualByteRange[1] + actualByteRange[3];
  const signedSlice = new Uint8Array(signedLen);
  signedSlice.set(pdfWithPlaceholder.subarray(0, contentsStart), 0);
  signedSlice.set(pdfWithPlaceholder.subarray(contentsEnd), contentsStart);

  // 6. Generate detached CMS / PKCS#7 SignedData (SHA-256 + optional PAdES-B-B ESSCertIDv2)
  const sigHex = buildDetachedCmsDerHex(signedSlice, parsed, subFilter, signDate);
  if (sigHex.length > SIGNATURE_HEX_PLACEHOLDER_LEN) {
    throw new Error(
      `CMS signature (${sigHex.length / 2} bytes) exceeded reserved placeholder (${
        SIGNATURE_HEX_PLACEHOLDER_LEN / 2
      } bytes).`
    );
  }

  const paddedHex = sigHex.padEnd(SIGNATURE_HEX_PLACEHOLDER_LEN, '0');
  for (let i = 0; i < paddedHex.length; i++) {
    pdfWithPlaceholder[contentsStart + 1 + i] = paddedHex.charCodeAt(i);
  }

  return pdfWithPlaceholder;
}

/** Reads the exact DER byte length from the leading ASN.1 tag+length header so trailing zero padding is stripped cleanly */
function trimDerZeroPadding(rawBytes: Uint8Array): Uint8Array {
  if (rawBytes.length < 2 || rawBytes[0] !== 0x30) return rawBytes;
  const lenByte = rawBytes[1];
  if (lenByte < 0x80) {
    return rawBytes.subarray(0, Math.min(rawBytes.length, 2 + lenByte));
  }
  const numLenBytes = lenByte & 0x7f;
  if (numLenBytes === 0 || 2 + numLenBytes > rawBytes.length) return rawBytes;
  let bodyLen = 0;
  for (let i = 0; i < numLenBytes; i++) {
    bodyLen = (bodyLen << 8) | rawBytes[2 + i];
  }
  return rawBytes.subarray(0, Math.min(rawBytes.length, 2 + numLenBytes + bodyLen));
}

function extractPdfDictField(dictText: string, key: string): string | undefined {
  // Match literal string with escaped parens support: /Key (value)
  const litRe = new RegExp(`\\/${key}\\s*\\(((?:\\\\.|[^\\\\)])*)\\)`);
  const litMatch = dictText.match(litRe);
  if (litMatch) {
    return litMatch[1].replace(/\\([()\\])/g, '$1');
  }
  // Match hex string: /Key <HEX> (supports UTF-16BE FEFF and ASCII/Latin-1)
  const hexRe = new RegExp(`\\/${key}\\s*<([0-9A-Fa-f\\s]+)>`);
  const hexMatch = dictText.match(hexRe);
  if (hexMatch) {
    const clean = hexMatch[1].replace(/\s+/g, '');
    const bytes = binaryStringToUint8(forge.util.hexToBytes(clean));
    if (bytes.length >= 2 && bytes[0] === 0xfe && bytes[1] === 0xff) {
      let out = '';
      for (let i = 2; i + 1 < bytes.length; i += 2) {
        out += String.fromCharCode((bytes[i] << 8) | bytes[i + 1]);
      }
      return out;
    }
    return new TextDecoder('latin1').decode(bytes);
  }
  // Match name: /Key /Name
  const nameRe = new RegExp(`\\/${key}\\s*\\/([A-Za-z0-9._-]+)`);
  const nameMatch = dictText.match(nameRe);
  if (nameMatch) return nameMatch[1];
  return undefined;
}

function verifyCmsHexIntoResult(
  baseResult: DigitalSignatureVerification,
  pdfBytes: Uint8Array,
  hexContent: string,
  precomputedHashes?: { sha256Hex?: string; sha384Hex?: string; sha512Hex?: string }
): DigitalSignatureVerification {
  try {
    const [b0, b1, b2, b3] = baseResult.byteRange;
    if (b1 > pdfBytes.length || b2 > pdfBytes.length || b2 + b3 > pdfBytes.length || b2 <= b1) {
      baseResult.error = 'ByteRange exceeds PDF file bounds.';
      return baseResult;
    }

    const rawDerBytes = binaryStringToUint8(forge.util.hexToBytes(hexContent));
    const trimmedDer = trimDerZeroPadding(rawDerBytes);
    const asn1 = forge.asn1.fromDer(
      forge.util.createBuffer(uint8ToBinaryString(trimmedDer), 'raw')
    );
    const p7 = forge.pkcs7.messageFromAsn1(asn1) as unknown as {
      certificates?: forge.pki.Certificate[];
      rawCapture?: {
        digestAlgorithm?: string;
        authenticatedAttributes?: forge.asn1.Asn1[];
        signature?: string;
        serial?: string;
      };
    };

    const certs = p7.certificates || [];
    const targetSerial = p7.rawCapture?.serial
      ? forge.util.bytesToHex(p7.rawCapture.serial).replace(/^0+/, '').toLowerCase()
      : null;
    const signerCert =
      (targetSerial
        ? certs.find((c) => c.serialNumber.replace(/^0+/, '').toLowerCase() === targetSerial)
        : undefined) ?? (certs.length === 1 ? certs[0] : undefined);
    if (!signerCert) {
      baseResult.verificationStatus = 'invalid';
      baseResult.error = 'Unable to match signer X.509 certificate inside PKCS#7 signature.';
      baseResult.verificationDetail = baseResult.error;
      return baseResult;
    }

    const { hexFormatted } = computeCertSha256(signerCert);
    baseResult.signerName = formatDistinguishedName(signerCert.subject.attributes);
    baseResult.issuerName = formatDistinguishedName(signerCert.issuer.attributes);
    baseResult.serialNumber = signerCert.serialNumber;
    baseResult.validFrom = signerCert.validity.notBefore.toISOString();
    baseResult.validTo = signerCert.validity.notAfter.toISOString();
    baseResult.sha256Fingerprint = hexFormatted;
    baseResult.certificateSelfSigned = baseResult.signerName === baseResult.issuerName;

    const digestOid = p7.rawCapture?.digestAlgorithm
      ? forge.asn1.derToOid(p7.rawCapture.digestAlgorithm)
      : OID_SHA256;

    const createMd = () => {
      if (digestOid === forge.pki.oids.sha384) return forge.md.sha384.create();
      if (digestOid === forge.pki.oids.sha512) return forge.md.sha512.create();
      if (digestOid === forge.pki.oids.sha1) return forge.md.sha1.create();
      return forge.md.sha256.create();
    };

    // Prefer Rust-precomputed SHA-256/384/512 digests when available from inspect_signatures_native
    let actualDocDigest: string | null = null;
    if (digestOid === forge.pki.oids.sha256 && precomputedHashes?.sha256Hex) {
      actualDocDigest = forge.util.hexToBytes(precomputedHashes.sha256Hex);
    } else if (digestOid === forge.pki.oids.sha384 && precomputedHashes?.sha384Hex) {
      actualDocDigest = forge.util.hexToBytes(precomputedHashes.sha384Hex);
    } else if (digestOid === forge.pki.oids.sha512 && precomputedHashes?.sha512Hex) {
      actualDocDigest = forge.util.hexToBytes(precomputedHashes.sha512Hex);
    }

    if (!actualDocDigest) {
      const signedSlice = new Uint8Array(b1 + b3);
      signedSlice.set(pdfBytes.subarray(b0, b0 + b1), 0);
      signedSlice.set(pdfBytes.subarray(b2, b2 + b3), b1);
      const docMd = createMd();
      docMd.update(uint8ToBinaryString(signedSlice), 'raw');
      actualDocDigest = docMd.digest().getBytes();
    }

    const authAttrs = p7.rawCapture?.authenticatedAttributes || [];
    const rawSig = p7.rawCapture?.signature;
    if (!rawSig) {
      baseResult.error = 'Missing cryptographic signature bytes in SignerInfo.';
      return baseResult;
    }

    const rsaPub = signerCert.publicKey as forge.pki.rsa.PublicKey;

    if (authAttrs.length > 0) {
      let embeddedDigest: string | null = null;
      for (const attr of authAttrs) {
        const children = attr.value as forge.asn1.Asn1[];
        if (!Array.isArray(children) || children.length < 2) continue;
        const attrOid = forge.asn1.derToOid(children[0].value as string);
        if (attrOid === forge.pki.oids.messageDigest) {
          const setChildren = children[1].value as forge.asn1.Asn1[];
          if (Array.isArray(setChildren) && setChildren[0]) {
            embeddedDigest = setChildren[0].value as string;
          }
        }
      }

      if (!embeddedDigest || embeddedDigest !== actualDocDigest) {
        baseResult.signatureIntact = false;
        baseResult.verificationStatus = 'invalid';
        baseResult.error = 'Document digest mismatch — PDF was tampered with after signing.';
        baseResult.verificationDetail = baseResult.error;
        return baseResult;
      }

      const attrsSet = forge.asn1.create(
        forge.asn1.Class.UNIVERSAL,
        forge.asn1.Type.SET,
        true,
        authAttrs
      );
      const attrsDer = forge.asn1.toDer(attrsSet).getBytes();
      const attrMd = createMd();
      attrMd.update(attrsDer, 'raw');
      baseResult.signatureIntact = rsaPub.verify(attrMd.digest().getBytes(), rawSig);
    } else {
      baseResult.signatureIntact = rsaPub.verify(actualDocDigest, rawSig);
    }

    baseResult.algorithm = 'RSA';
    baseResult.chainLength = certs.length;
    baseResult.certificateExpired =
      Date.now() > signerCert.validity.notAfter.getTime() ||
      Date.now() < signerCert.validity.notBefore.getTime();

    if (!baseResult.signatureIntact) {
      baseResult.verificationStatus = 'invalid';
      baseResult.error = 'RSA cryptographic signature verification failed.';
      baseResult.verificationDetail = baseResult.error;
    } else if (!baseResult.coversWholeDocument) {
      baseResult.verificationStatus = 'modifiedAfterSigning';
      baseResult.verificationDetail = 'Document had incremental updates appended after signing.';
    } else if (baseResult.certificateExpired) {
      baseResult.verificationStatus = 'expired';
      baseResult.verificationDetail =
        'Cryptographic signature intact, but X.509 certificate is expired.';
    } else if (baseResult.certificateSelfSigned) {
      baseResult.verificationStatus = 'selfSignedValid';
      baseResult.verificationDetail = 'Valid RSA CMS signature (self-signed certificate).';
    } else {
      // Web runtime does not have OS Trusted Root Store access -> never fabricate trustedValid
      baseResult.verificationStatus = 'unverifiedIssuer';
      baseResult.verificationDetail =
        'Cryptographically valid RSA CMS signature (CA issuer not verified against OS Root Store in Web mode).';
    }
  } catch (err) {
    baseResult.signatureIntact = false;
    baseResult.verificationStatus = 'invalid';
    baseResult.error = err instanceof Error ? err.message : String(err);
    baseResult.verificationDetail = baseResult.error;
  }
  return baseResult;
}

/**
 * Cryptographically verifies all embedded PKCS#7 / PAdES digital signatures in a PDF buffer
 * (synchronous JS scanner for Web/PWA and unit tests).
 */
export function verifyPdfDigitalSignatures(pdfBytes: Uint8Array): DigitalSignatureVerification[] {
  const latin1 = uint8ToBinaryString(pdfBytes);
  const results: DigitalSignatureVerification[] = [];

  const brRegex = /\/ByteRange\s*\[\s*(\d+)\s+(\d+)\s+(\d+)\s+(\d+)\s*\]/g;
  let match: RegExpExecArray | null;
  let sigIndex = 0;

  while ((match = brRegex.exec(latin1)) !== null) {
    sigIndex += 1;
    const b0 = parseInt(match[1], 10);
    const b1 = parseInt(match[2], 10);
    const b2 = parseInt(match[3], 10);
    const b3 = parseInt(match[4], 10);
    const byteRange: [number, number, number, number] = [b0, b1, b2, b3];

    // Grab dictionary slices BEFORE and AFTER the huge <Contents> hex gap so /Reason, /Location, /M, /Name
    // are always found regardless of signature placeholder size (16 KB, 32 KB, etc.)
    const preStart = Math.max(0, Math.min(match.index, b0 + b1) - 2048);
    const preEnd = Math.min(latin1.length, Math.max(match.index + match[0].length, b0 + b1));
    const postStart = Math.min(latin1.length, Math.max(b2, match.index + match[0].length));
    const postEnd = Math.min(latin1.length, postStart + 2048);
    const aroundBr = `${latin1.slice(preStart, preEnd)} ${latin1.slice(postStart, postEnd)}`;
    const subFilter = extractPdfDictField(aroundBr, 'SubFilter') || 'adbe.pkcs7.detached';
    const isPades = subFilter.toLowerCase().includes('cades');
    const reason = extractPdfDictField(aroundBr, 'Reason');
    const location = extractPdfDictField(aroundBr, 'Location');
    const contactInfo = extractPdfDictField(aroundBr, 'ContactInfo');
    const pdfSignerName = extractPdfDictField(aroundBr, 'Name');
    const pdfDate = parsePdfDate(extractPdfDictField(aroundBr, 'M'));

    const coversWholeDocument =
      b0 === 0 &&
      b1 >= 0 &&
      b2 >= b1 &&
      b3 >= 0 &&
      b2 + b3 === pdfBytes.length;

    const baseResult: DigitalSignatureVerification = {
      id: `sig_verify_${sigIndex}`,
      fieldName: `Signature #${sigIndex}`,
      signerName: pdfSignerName || 'Unknown Signer',
      issuerName: 'Unknown Issuer',
      serialNumber: '',
      reason,
      location,
      contactInfo,
      signingTime: pdfDate,
      subFilter,
      isPades,
      byteRange,
      coversWholeDocument,
      signatureIntact: false,
      certificateSelfSigned: false,
      sha256Fingerprint: '',
    };

    // Strict anti-Shadow-Attack validation on Web: gap [b0+b1 .. b2] MUST be strictly `<hex>` with only hex/whitespace
    const gapText = b2 > b0 + b1 && b2 <= latin1.length ? latin1.slice(b0 + b1, b2) : '';
    const strictHexMatch = /^\s*<([0-9A-Fa-f\s]+)>\s*$/.exec(gapText);
    if (!strictHexMatch) {
      baseResult.signatureIntact = false;
      baseResult.verificationStatus = 'invalid';
      baseResult.error = 'ByteRange gap does not contain a valid <hex> CMS signature (possible PDF Shadow Attack).';
      baseResult.verificationDetail = baseResult.error;
      results.push(baseResult);
      continue;
    }
    const hexContent = strictHexMatch[1].replace(/\s+/g, '');

    results.push(verifyCmsHexIntoResult(baseResult, pdfBytes, hexContent));
  }

  return results;
}

/**
 * Verifies all digital signatures in a PDF document.
 * On Desktop, walks the true PDF object graph (`/AcroForm` + `/Annots`) and performs pure-Rust
 * RSA/ECDSA-P256 cryptographic + X.509 certificate trust-chain verification via `minpdf-core`
 * (`inspect_signatures_native`). On Web/PWA, falls back to `node-forge`.
 */
export async function verifyPdfDigitalSignaturesAsync(
  pdfBytes: Uint8Array,
  password?: string
): Promise<DigitalSignatureVerification[]> {
  const bridge = getPlatformBridge();
  if (bridge.isDesktop) {
    const nativeSigs = await bridge.inspectSignaturesNative(pdfBytes, password);
    if (nativeSigs !== null) {
      return nativeSigs.map((sig, idx) => {
        const subFilter = sig.subFilter || 'adbe.pkcs7.detached';
        const status: SignatureVerificationStatus = sig.verificationStatus || 'invalid';
        const signatureIntact =
          status === 'trustedValid' ||
          status === 'selfSignedValid' ||
          status === 'unverifiedIssuer' ||
          status === 'expired' ||
          status === 'modifiedAfterSigning';

        const result: DigitalSignatureVerification = {
          id: `sig_native_${idx + 1}`,
          fieldName: sig.fieldName || `Signature #${idx + 1}`,
          signerName: sig.certSubject || sig.signerName || 'Unknown Signer',
          issuerName: sig.certIssuer || 'Unknown Issuer',
          serialNumber: sig.certSerialNumber || '',
          reason: sig.reason || undefined,
          location: sig.location || undefined,
          contactInfo: sig.contactInfo || undefined,
          signingTime: parsePdfDate(sig.signingTime),
          validFrom: sig.certValidFrom || undefined,
          validTo: sig.certValidTo || undefined,
          subFilter,
          isPades: subFilter.toLowerCase().includes('cades'),
          byteRange: sig.byteRange,
          coversWholeDocument: sig.coversWholeDocument,
          signatureIntact,
          certificateSelfSigned: sig.certSelfSigned,
          sha256Fingerprint: sig.certFingerprintSha256 || '',
          verificationStatus: status,
          verificationDetail: sig.verificationDetail || undefined,
          algorithm: sig.certAlgorithm || undefined,
          chainVerified: sig.certChainVerified,
          chainLength: sig.certChainLength,
          certificateExpired: sig.certExpired,
        };

        if (!sig.byteRangeValid) {
          result.signatureIntact = false;
          result.verificationStatus = 'invalid';
          result.error = sig.verificationDetail || 'ByteRange is invalid or exceeds PDF file bounds.';
        } else if (status === 'invalid' || status === 'legacyUnverified') {
          result.error = sig.verificationDetail || 'Cryptographic signature verification failed.';
        }

        return result;
      });
    }
  }
  return verifyPdfDigitalSignatures(pdfBytes);
}
