import type { PdfMetadataInfo, PdfSecurityConfig, SystemFontFamily } from '@/types/pdf';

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

export interface PlatformBridge {
  readonly isDesktop: boolean;
  openPdfDialog(multiple?: boolean): Promise<OpenedPdfSource[]>;
  readPdfFromPath(filePath: string): Promise<OpenedPdfSource>;
  getStartupFiles(): Promise<string[]>;
  savePdfInPlace(
    source: { name: string; filePath?: string; fileHandle?: FileSystemFileHandle },
    bytes: Uint8Array
  ): Promise<SaveResult>;
  savePdfAs(defaultName: string, bytes: Uint8Array): Promise<SaveResult>;
  saveBinaryFile(defaultName: string, bytes: Uint8Array, mimeType: string): Promise<boolean>;
  mergePdfsNative(fileBuffers: Uint8Array[]): Promise<Uint8Array>;
  splitPdfNative(bytes: Uint8Array, ranges: number[][]): Promise<Uint8Array[]>;
  compressPdfNative(
    bytes: Uint8Array,
    preset: 'extreme' | 'balanced' | 'lossless',
    password?: string
  ): Promise<Uint8Array>;
  removeTextOperatorsInRect(
    bytes: Uint8Array,
    pageNumber: number,
    pdfRect: [number, number, number, number]
  ): Promise<Uint8Array>;
  sanitizeRedactedPdf(
    bytes: Uint8Array,
    regions: RedactionRegionPayload[]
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
  windowClose(): Promise<void>;
  windowStartDragging(): Promise<void>;
  windowSetFullscreen(fullscreen: boolean): Promise<void>;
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
