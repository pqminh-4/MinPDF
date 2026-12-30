import type {
  PdfMetadataInfo,
  PdfSecurityConfig,
  SignatureVerificationStatus,
  SystemFontFamily,
} from '@/types/pdf';

export interface OpenedPdfSource {
  name: string;
  filePath?: string;
  fileHandle?: FileSystemFileHandle;
  bytes: Uint8Array;
  lastModified: number;
}

export interface SaveResult {
  success: boolean;
  filePath?: string;
  fileHandle?: FileSystemFileHandle;
  fileName?: string;
  bytesWritten?: number;
  error?: string;
}

export interface RedactionRegionPayload {
  page_number: number;
  x0: number;
  y0: number;
  x1: number;
  y1: number;
}

export interface NativePdfPermissions {
  print: boolean;
  highResPrint: boolean;
  modify: boolean;
  copy: boolean;
  annotate: boolean;
  fillForms: boolean;
  extractAccessibility: boolean;
  assemble: boolean;
}

export interface NativePdfEncryptionInfo {
  isEncrypted: boolean;
  version: number;
  revision: number;
  keyBits: number;
  hasUserPassword?: boolean;
  permissions: NativePdfPermissions;
}

export interface NativeAnnotationReplyDto {
  id: string;
  author: string;
  text: string;
  createdAt: string;
}

export interface NativeInteractiveAnnotationDto {
  id: string;
  pageNumber: number;
  kind: string;
  rect?: [number, number, number, number] | null;
  quadRects: Array<[number, number, number, number]>;
  points: Array<[number, number]>;
  colorHex: string;
  fillColorHex?: string | null;
  opacity: number;
  strokeWidth: number;
  text: string;
  author: string;
  subject: string;
  createdAt: string;
  replies: NativeAnnotationReplyDto[];
  nativeObjNum?: number | null;
}

export interface NativeIncrementalSignRequest {
  signerName: string;
  reason: string;
  location: string;
  contactInfo: string;
  pageNumber: number;
  visibleRect?: [number, number, number, number];
  signingTimePdf?: string;
  subFilter?: string;
}

export interface NativePreparedSigMeta {
  fieldName: string;
  byteRange: [number, number, number, number];
  contentsHexOffset: number;
  contentsHexLen: number;
  sha256Hex: string;
}

export interface NativePreparedSigPayload {
  meta: NativePreparedSigMeta;
  pdfBase64: string;
}

export type SigningKeyAlgorithm = 'rsa2048' | 'ecdsaP256';

export interface NativeCertInfoDto {
  subjectName: string;
  issuerName: string;
  serialNumber: string;
  validFrom: string;
  validTo: string;
  algorithm: string;
  isSelfSigned: boolean;
  sha256Fingerprint: string;
  chainLength: number;
}

export interface NativeGeneratePkcs12Params {
  commonName: string;
  organization: string;
  algorithm?: SigningKeyAlgorithm;
  validityDays?: number;
  password: string;
}

export interface NativeGeneratedPkcs12Payload {
  p12Base64: string;
  info: NativeCertInfoDto;
}

export interface NativeSignPdfPkcs12Request {
  p12Password: string;
  reason: string;
  location: string;
  contactInfo: string;
  pageNumber: number;
  visibleRect?: [number, number, number, number];
  signingTimePdf?: string;
  subFilter?: string;
}

export interface NativeInspectedPdfSignature {
  fieldName: string;
  signerName: string;
  reason: string;
  location: string;
  contactInfo: string;
  signingTime: string;
  subFilter: string;
  byteRange: [number, number, number, number];
  byteRangeValid: boolean;
  coversWholeDocument: boolean;
  cmsDerHex: string;
  sha256Hex: string;
  sha384Hex: string;
  sha512Hex: string;
  verificationStatus: SignatureVerificationStatus;
  verificationDetail: string;
  certSubject: string;
  certIssuer: string;
  certSerialNumber: string;
  certValidFrom: string;
  certValidTo: string;
  certAlgorithm: string;
  certFingerprintSha256: string;
  certSelfSigned: boolean;
  certChainVerified: boolean;
  certChainLength: number;
  certExpired: boolean;
  certTrustedByOs?: boolean;
}

export interface WinRtOcrEnvInfo {
  available: boolean;
  languages: string[];
  hasVietnamese: boolean;
  hasEnglish: boolean;
  maxImageDimension?: number;
}

export interface WinRtOcrWordDto {
  text: string;
  rect: { x: number; y: number; width: number; height: number };
  confidence: number;
}

export interface WinRtOcrPageResult {
  pageNumber: number;
  text: string;
  words: WinRtOcrWordDto[];
  engineName: string;
}

export interface PlatformBridge {
  readonly isDesktop: boolean;
  openPdfDialog(multiple?: boolean): Promise<OpenedPdfSource[]>;
  readPdfFromPath(filePath: string): Promise<OpenedPdfSource>;
  statFileMtime(filePath: string): Promise<number | null>;
  getStartupFiles(): Promise<string[]>;
  savePdfInPlace(
    source: { name: string; filePath?: string; fileHandle?: FileSystemFileHandle },
    bytes: Uint8Array
  ): Promise<SaveResult>;
  savePdfAs(defaultName: string, bytes: Uint8Array): Promise<SaveResult>;
  saveBinaryFile(defaultName: string, bytes: Uint8Array, mimeType: string): Promise<boolean>;
  mergePdfsNative(
    fileBuffers: Uint8Array[],
    passwords?: Array<string | null>
  ): Promise<Uint8Array>;
  splitPdfNative(
    bytes: Uint8Array,
    ranges: number[][],
    password?: string
  ): Promise<Uint8Array[]>;
  compressPdfNative(
    bytes: Uint8Array,
    preset: 'extreme' | 'balanced' | 'lossless',
    password?: string
  ): Promise<Uint8Array>;
  removeTextOperatorsInRect(
    bytes: Uint8Array,
    pageNumber: number,
    pdfRect: [number, number, number, number],
    password?: string
  ): Promise<Uint8Array>;
  sanitizeRedactedPdf(
    bytes: Uint8Array,
    regions: RedactionRegionPayload[],
    password?: string
  ): Promise<Uint8Array>;
  scrubMetadata(bytes: Uint8Array, password?: string): Promise<Uint8Array>;
  readMetadata(bytes: Uint8Array, password?: string): Promise<PdfMetadataInfo | null>;
  updateMetadata(bytes: Uint8Array, meta: PdfMetadataInfo, password?: string): Promise<Uint8Array>;
  encryptPdf(
    bytes: Uint8Array,
    config: PdfSecurityConfig,
    currentPassword?: string
  ): Promise<Uint8Array>;
  decryptPdf(bytes: Uint8Array, currentPassword?: string): Promise<Uint8Array>;
  inspectEncryption(bytes: Uint8Array): Promise<NativePdfEncryptionInfo | null>;
  readAnnotationsNative(
    bytes: Uint8Array,
    password?: string
  ): Promise<NativeInteractiveAnnotationDto[] | null>;
  applyAnnotationsNative(
    bytes: Uint8Array,
    annotations: NativeInteractiveAnnotationDto[],
    deletedNativeAnnotIds: number[],
    password?: string
  ): Promise<Uint8Array | null>;
  parsePkcs12Native(p12Bytes: Uint8Array, password: string): Promise<NativeCertInfoDto | null>;
  generatePkcs12Native(
    params: NativeGeneratePkcs12Params
  ): Promise<NativeGeneratedPkcs12Payload | null>;
  signPdfWithPkcs12Native(
    pdfBytes: Uint8Array,
    p12Bytes: Uint8Array,
    request: NativeSignPdfPkcs12Request
  ): Promise<Uint8Array | null>;
  prepareSignatureNative(
    bytes: Uint8Array,
    request: NativeIncrementalSignRequest
  ): Promise<NativePreparedSigPayload | null>;
  finalizeSignatureNative(
    preparedPdfBytes: Uint8Array,
    contentsHexOffset: number,
    contentsHexLen: number,
    cmsDerHex: string
  ): Promise<Uint8Array>;
  inspectSignaturesNative(
    bytes: Uint8Array,
    password?: string
  ): Promise<NativeInspectedPdfSignature[] | null>;
  inspectWinRtOcrEnv(): Promise<WinRtOcrEnvInfo>;
  recognizePageWinRtOcr(
    rgbaBytes: Uint8Array,
    params: { pageNumber: number; width: number; height: number; language: string }
  ): Promise<WinRtOcrPageResult | null>;
  onDesktopDrop(
    onDropPaths: (paths: string[]) => void,
    onDragHover?: (hovering: boolean) => void
  ): Promise<() => void>;
  onExternalOpenFiles(onOpenPaths: (paths: string[]) => void): Promise<() => void>;
  listSystemFonts(): Promise<SystemFontFamily[]>;
  readSystemFontBytes(path: string): Promise<Uint8Array>;
  pickLocalFontFiles(): Promise<Array<{ name: string; bytes: Uint8Array }>>;
  confirmDialog(message: string, title?: string): Promise<boolean>;
  onWindowCloseRequested(shouldAllowClose: () => boolean | Promise<boolean>): Promise<() => void>;
  windowMinimize(): Promise<void>;
  windowToggleMaximize(): Promise<void>;
  windowIsMaximized(): Promise<boolean>;
  windowClose(): Promise<void>;
  windowStartDragging(): Promise<void>;
  windowSetFullscreen(fullscreen: boolean): Promise<void>;
  openExternalUrl(url: string): Promise<void>;
}

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

import { createTauriAdapter } from './tauriAdapter';
import { createWebAdapter } from './webAdapter';

let cachedBridge: PlatformBridge | null = null;

export function getPlatformBridge(): PlatformBridge {
  if (!cachedBridge) {
    cachedBridge = isTauriRuntime() ? createTauriAdapter() : createWebAdapter();
  }
  return cachedBridge;
}
