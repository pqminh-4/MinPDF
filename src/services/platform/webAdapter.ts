import {
  PDFDict,
  PDFDocument,
  PDFInvalidObject,
  PDFName,
  PDFNumber,
  PDFRawStream,
  PDFRef,
} from '@cantoo/pdf-lib';
import type { PdfMetadataInfo, PdfSecurityConfig } from '@/types/pdf';
import type {
  OpenedPdfSource,
  PlatformBridge,
  RedactionRegionPayload,
  SaveResult,
} from './platformBridge';

declare global {
  interface Window {
    showOpenFilePicker?: (options?: {
      multiple?: boolean;
      types?: Array<{ description?: string; accept: Record<string, string[]> }>;
    }) => Promise<FileSystemFileHandle[]>;
    showSaveFilePicker?: (options?: {
      suggestedName?: string;
      types?: Array<{ description?: string; accept: Record<string, string[]> }>;
    }) => Promise<FileSystemFileHandle>;
  }
}

function stripEncryptionTrailer(doc: PDFDocument): boolean {
  const encRef = doc.context.trailerInfo.Encrypt;
  let had = Boolean(encRef);
  if (encRef) {
    if (encRef instanceof PDFRef) {
      doc.context.delete(encRef);
    }
    doc.context.trailerInfo.Encrypt = undefined;
  }
  for (const [ref, obj] of doc.context.enumerateIndirectObjects()) {
    if (obj instanceof PDFInvalidObject) {
      try {
        const raw = new Uint8Array(obj.sizeInBytes());
        obj.copyBytesInto(raw, 0);
        const text = new TextDecoder('latin1').decode(raw);
        if (text.includes('/XRef') || text.includes('/Encrypt')) {
          doc.context.delete(ref);
          if (text.includes('/Encrypt')) had = true;
        }
      } catch {
        // ignore
      }
    } else if (
      obj instanceof PDFDict &&
      obj.get(PDFName.of('Filter')) === PDFName.of('Standard') &&
      obj.has(PDFName.of('V')) &&
      obj.has(PDFName.of('U')) &&
      obj.has(PDFName.of('O'))
    ) {
      doc.context.delete(ref);
      had = true;
    }
  }
  doc.context.security = undefined;
  return had;
}

function triggerBrowserDownload(name: string, bytes: Uint8Array, mimeType: string) {
  const safeCopy = new Uint8Array(bytes.byteLength);
  safeCopy.set(bytes);
  const blob = new Blob([safeCopy.buffer], { type: mimeType });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement('a');
  anchor.href = url;
  anchor.download = name;
  document.body.appendChild(anchor);
  anchor.click();
  anchor.remove();
  setTimeout(() => URL.revokeObjectURL(url), 4000);
}

function pickFilesViaInput(accept: string, multiple: boolean): Promise<File[]> {
  return new Promise((resolve) => {
    const input = document.createElement('input');
    input.type = 'file';
    input.accept = accept;
    input.multiple = multiple;
    input.onchange = () => {
      resolve(Array.from(input.files || []));
    };
    input.click();
  });
}

function loadPdfOpts(password?: string) {
  return password ? { password } : { ignoreEncryption: true };
}

/** Re-encodes large JPEG image XObjects in-browser using HTMLCanvasElement for real Web compression */
async function recompressJpegInBrowser(
  rawBytes: Uint8Array,
  maxDim: number,
  quality: number,
  allowResize: boolean
): Promise<{ bytes: Uint8Array; width: number; height: number } | null> {
  if (typeof document === 'undefined' || typeof createImageBitmap !== 'function') {
    return null;
  }
  try {
    const safeCopy = new Uint8Array(rawBytes.byteLength);
    safeCopy.set(rawBytes);
    const blob = new Blob([safeCopy.buffer], { type: 'image/jpeg' });
    const bitmap = await createImageBitmap(blob);
    let targetW = bitmap.width;
    let targetH = bitmap.height;
    if (allowResize && (targetW > maxDim || targetH > maxDim)) {
      const ratio = Math.min(maxDim / targetW, maxDim / targetH);
      targetW = Math.max(1, Math.round(targetW * ratio));
      targetH = Math.max(1, Math.round(targetH * ratio));
    }
    const canvas = document.createElement('canvas');
    canvas.width = targetW;
    canvas.height = targetH;
    const ctx = canvas.getContext('2d');
    if (!ctx) {
      bitmap.close();
      return null;
    }
    ctx.drawImage(bitmap, 0, 0, targetW, targetH);
    bitmap.close();
    const outBlob = await new Promise<Blob | null>((resolve) =>
      canvas.toBlob((b) => resolve(b), 'image/jpeg', quality)
    );
    if (!outBlob) return null;
    const encoded = new Uint8Array(await outBlob.arrayBuffer());
    if (encoded.byteLength + 64 < rawBytes.byteLength) {
      return { bytes: encoded, width: targetW, height: targetH };
    }
    return null;
  } catch {
    return null;
  }
}

export function createWebAdapter(): PlatformBridge {
  return {
    isDesktop: false,

    async openPdfDialog(multiple = true): Promise<OpenedPdfSource[]> {
      if (typeof window.showOpenFilePicker === 'function') {
        try {
          const handles = await window.showOpenFilePicker({
            multiple,
            types: [{ description: 'PDF Document', accept: { 'application/pdf': ['.pdf'] } }],
          });
          const out: OpenedPdfSource[] = [];
          for (const handle of handles) {
            const file = await handle.getFile();
            const buffer = await file.arrayBuffer();
            out.push({
              name: file.name,
              fileHandle: handle,
              bytes: new Uint8Array(buffer),
              lastModified: file.lastModified,
            });
          }
          return out;
        } catch (err) {
          if ((err as DOMException)?.name === 'AbortError') return [];
        }
      }

      const files = await pickFilesViaInput('.pdf,application/pdf', multiple);
      const out: OpenedPdfSource[] = [];
      for (const file of files) {
        const buffer = await file.arrayBuffer();
        out.push({
          name: file.name,
          bytes: new Uint8Array(buffer),
          lastModified: file.lastModified,
        });
      }
      return out;
    },

    async readPdfFromPath(): Promise<OpenedPdfSource> {
      throw new Error('Direct disk path loading is only available in the Tauri Desktop app.');
    },

    async statFileMtime(): Promise<number | null> {
      return null;
    },

    async getStartupFiles(): Promise<string[]> {
      return [];
    },

    async savePdfInPlace(source, bytes): Promise<SaveResult> {
      if (source.fileHandle && 'createWritable' in source.fileHandle) {
        try {
          const writable = await source.fileHandle.createWritable();
          const safeCopy = new Uint8Array(bytes.byteLength);
          safeCopy.set(bytes);
          await writable.write(safeCopy);
          await writable.close();
          return {
            success: true,
            fileHandle: source.fileHandle,
            fileName: source.name,
            bytesWritten: bytes.byteLength,
          };
        } catch {
          // Fall back to Save As
        }
      }
      return this.savePdfAs(source.name, bytes);
    },

    async savePdfAs(defaultName, bytes): Promise<SaveResult> {
      const fileName = defaultName.endsWith('.pdf') ? defaultName : `${defaultName}.pdf`;
      if (typeof window.showSaveFilePicker === 'function') {
        try {
          const handle = await window.showSaveFilePicker({
            suggestedName: fileName,
            types: [{ description: 'PDF Document', accept: { 'application/pdf': ['.pdf'] } }],
          });
          const writable = await handle.createWritable();
          const safeCopy = new Uint8Array(bytes.byteLength);
          safeCopy.set(bytes);
          await writable.write(safeCopy);
          await writable.close();
          return {
            success: true,
            fileHandle: handle,
            fileName: handle.name || fileName,
            bytesWritten: bytes.byteLength,
          };
        } catch (err) {
          if ((err as DOMException)?.name === 'AbortError') {
            return { success: false, error: 'cancelled' };
          }
        }
      }

      triggerBrowserDownload(fileName, bytes, 'application/pdf');
      return { success: true, fileName, bytesWritten: bytes.byteLength };
    },

    async saveBinaryFile(defaultName, bytes, mimeType): Promise<boolean> {
      triggerBrowserDownload(defaultName, bytes, mimeType);
      return true;
    },

    async mergePdfsNative(
      fileBuffers: Uint8Array[],
      passwords?: Array<string | null>
    ): Promise<Uint8Array> {
      const merged = await PDFDocument.create();
      for (let i = 0; i < fileBuffers.length; i++) {
        const buf = fileBuffers[i];
        const pwd = passwords?.[i] || undefined;
        const src = await PDFDocument.load(buf, loadPdfOpts(pwd));
        const copied = await merged.copyPages(src, src.getPageIndices());
        copied.forEach((p) => merged.addPage(p));
      }
      return new Uint8Array(await merged.save({ useObjectStreams: true }));
    },

    async splitPdfNative(
      bytes: Uint8Array,
      ranges: number[][],
      password?: string
    ): Promise<Uint8Array[]> {
      const src = await PDFDocument.load(bytes, loadPdfOpts(password));
      const outputs: Uint8Array[] = [];
      for (const range of ranges) {
        const doc = await PDFDocument.create();
        const zeroBased = range
          .map((n) => n - 1)
          .filter((idx) => idx >= 0 && idx < src.getPageCount());
        if (zeroBased.length === 0) continue;
        const copied = await doc.copyPages(src, zeroBased);
        copied.forEach((p) => doc.addPage(p));
        outputs.push(new Uint8Array(await doc.save({ useObjectStreams: true })));
      }
      return outputs;
    },

    async compressPdfNative(bytes, preset, password): Promise<Uint8Array> {
      const doc = await PDFDocument.load(bytes, loadPdfOpts(password));
      const wasEncrypted = stripEncryptionTrailer(doc);

      if (preset === 'balanced' || preset === 'extreme') {
        const maxDim = preset === 'extreme' ? 1000 : 1650;
        const quality = preset === 'extreme' ? 0.58 : 0.76;

        const entries = doc.context.enumerateIndirectObjects();
        for (const [ref, obj] of entries) {
          if (!(obj instanceof PDFRawStream)) continue;
          const dict = obj.dict;
          const subtype = dict.get(PDFName.of('Subtype'));
          const filter = dict.get(PDFName.of('Filter'));
          if (subtype !== PDFName.of('Image') || filter !== PDFName.of('DCTDecode')) continue;
          if (obj.contents.byteLength <= 8192) continue;
          if (dict.get(PDFName.of('ImageMask')) || dict.get(PDFName.of('Mask'))) continue;
          const cs = dict.get(PDFName.of('ColorSpace'));
          if (cs === PDFName.of('DeviceCMYK') && dict.get(PDFName.of('Decode'))) continue;

          const hasSmask = Boolean(dict.get(PDFName.of('SMask')));
          const res = await recompressJpegInBrowser(obj.contents, maxDim, quality, !hasSmask);
          if (res) {
            dict.set(PDFName.of('Width'), PDFNumber.of(res.width));
            dict.set(PDFName.of('Height'), PDFNumber.of(res.height));
            dict.set(PDFName.of('ColorSpace'), PDFName.of('DeviceRGB'));
            dict.set(PDFName.of('BitsPerComponent'), PDFNumber.of(8));
            dict.set(PDFName.of('Filter'), PDFName.of('DCTDecode'));
            dict.set(PDFName.of('Length'), PDFNumber.of(res.bytes.byteLength));
            dict.delete(PDFName.of('Decode'));
            dict.delete(PDFName.of('DecodeParms'));
            doc.context.assign(ref, PDFRawStream.of(dict, res.bytes));
          }
        }
      }

      if (preset === 'extreme') {
        doc.setTitle('');
        doc.setAuthor('');
        doc.setSubject('');
        doc.setKeywords([]);
      }
      if (wasEncrypted && password) {
        await doc.encrypt({ userPassword: password, ownerPassword: password });
      }
      return new Uint8Array(
        await doc.save({ useObjectStreams: true, addDefaultPage: false, objectsPerTick: 100 })
      );
    },

    async removeTextOperatorsInRect(bytes): Promise<Uint8Array> {
      return bytes;
    },

    async sanitizeRedactedPdf(
      bytes,
      _regions: RedactionRegionPayload[],
      password?: string
    ): Promise<Uint8Array> {
      // Selective raster-burn redaction is performed in pdfSerializer; here we scrub metadata cleanly
      const doc = await PDFDocument.load(bytes, loadPdfOpts(password));
      stripEncryptionTrailer(doc);
      doc.setTitle('');
      doc.setAuthor('');
      doc.setSubject('');
      doc.setKeywords([]);
      doc.setCreator('MinPDF Redacted');
      doc.setProducer('MinPDF');
      return new Uint8Array(await doc.save({ useObjectStreams: true }));
    },

    async scrubMetadata(bytes, password): Promise<Uint8Array> {
      const doc = await PDFDocument.load(bytes, loadPdfOpts(password));
      const wasEncrypted = stripEncryptionTrailer(doc);
      doc.setTitle('');
      doc.setAuthor('');
      doc.setSubject('');
      doc.setKeywords([]);
      doc.setCreator('');
      doc.setProducer('');
      doc.catalog.delete(PDFName.of('Metadata'));
      doc.catalog.delete(PDFName.of('PieceInfo'));
      if (wasEncrypted && password) {
        await doc.encrypt({ userPassword: password, ownerPassword: password });
      }
      return new Uint8Array(await doc.save({ useObjectStreams: true }));
    },

    async readMetadata(bytes, password): Promise<PdfMetadataInfo | null> {
      try {
        const doc = await PDFDocument.load(bytes, loadPdfOpts(password));
        return {
          title: doc.getTitle() || '',
          author: doc.getAuthor() || '',
          subject: doc.getSubject() || '',
          keywords: doc.getKeywords() || '',
          creator: doc.getCreator() || '',
          producer: doc.getProducer() || '',
          creationDate: doc.getCreationDate()?.toISOString(),
          modificationDate: doc.getModificationDate()?.toISOString(),
          isEncrypted: Boolean(password),
          fileSizeBytes: bytes.byteLength,
        };
      } catch {
        return null;
      }
    },

    async updateMetadata(bytes, meta, password): Promise<Uint8Array> {
      const doc = await PDFDocument.load(bytes, loadPdfOpts(password));
      const wasEncrypted = stripEncryptionTrailer(doc);
      doc.setTitle(meta.title ?? '');
      doc.setAuthor(meta.author ?? '');
      doc.setSubject(meta.subject ?? '');
      doc.setKeywords(
        (meta.keywords ?? '')
          .split(',')
          .map((k) => k.trim())
          .filter(Boolean)
      );
      doc.setCreator(meta.creator ?? '');
      doc.setProducer(meta.producer ?? '');
      if (wasEncrypted && password) {
        await doc.encrypt({ userPassword: password, ownerPassword: password });
      }
      return new Uint8Array(await doc.save({ useObjectStreams: true }));
    },

    async encryptPdf(bytes, config: PdfSecurityConfig, currentPassword): Promise<Uint8Array> {
      const doc = await PDFDocument.load(bytes, loadPdfOpts(currentPassword));
      stripEncryptionTrailer(doc);
      await doc.encrypt({
        userPassword: config.userPassword || undefined,
        ownerPassword: config.ownerPassword || config.userPassword || 'minpdf-owner',
        permissions: {
          printing: config.allowPrint ? 'highResolution' : false,
          copying: config.allowCopy,
          modifying: config.allowModify,
          annotating: config.allowAnnotate,
          fillingForms: config.allowAnnotate,
          contentAccessibility: true,
          documentAssembly: config.allowModify,
        },
      });
      return new Uint8Array(await doc.save());
    },

    async decryptPdf(bytes, currentPassword): Promise<Uint8Array> {
      const doc = await PDFDocument.load(bytes, loadPdfOpts(currentPassword));
      stripEncryptionTrailer(doc);
      return new Uint8Array(await doc.save({ useObjectStreams: true }));
    },

    async inspectEncryption() {
      return null;
    },

    async readAnnotationsNative() {
      return null;
    },

    async applyAnnotationsNative() {
      return null;
    },

    async parsePkcs12Native() {
      return null;
    },

    async generatePkcs12Native() {
      return null;
    },

    async signPdfWithPkcs12Native() {
      return null;
    },

    async prepareSignatureNative() {
      return null;
    },

    async finalizeSignatureNative() {
      throw new Error('Incremental native signature finalization is only available on Desktop.');
    },

    async inspectSignaturesNative() {
      return null;
    },

    async inspectWinRtOcrEnv() {
      return { available: false, languages: [], hasVietnamese: false, hasEnglish: false };
    },

    async recognizePageWinRtOcr() {
      return null;
    },

    async onDesktopDrop(): Promise<() => void> {
      return () => {};
    },

    async onExternalOpenFiles(): Promise<() => void> {
      return () => {};
    },

    async listSystemFonts() {
      return [];
    },

    async readSystemFontBytes(): Promise<Uint8Array> {
      throw new Error('System font file paths are only readable in Desktop mode.');
    },

    async pickLocalFontFiles(): Promise<Array<{ name: string; bytes: Uint8Array }>> {
      if (typeof document === 'undefined') return [];
      return new Promise((resolve) => {
        const input = document.createElement('input');
        input.type = 'file';
        input.accept = '.ttf,.otf,font/ttf,font/otf';
        input.multiple = true;
        input.onchange = async () => {
          const files = Array.from(input.files || []);
          const results: Array<{ name: string; bytes: Uint8Array }> = [];
          for (const f of files) {
            try {
              const ab = await f.arrayBuffer();
              results.push({ name: f.name, bytes: new Uint8Array(ab) });
            } catch {
              // ignore unreadable
            }
          }
          resolve(results);
        };
        input.click();
      });
    },

    async confirmDialog(message: string): Promise<boolean> {
      return typeof window !== 'undefined' ? window.confirm(message) : true;
    },

    async onWindowCloseRequested(): Promise<() => void> {
      return () => {};
    },

    async windowMinimize() {},
    async windowToggleMaximize() {},
    async windowIsMaximized() {
      return false;
    },
    async windowClose() {},
    async windowStartDragging() {},
    async windowSetFullscreen(fullscreen: boolean) {
      try {
        if (fullscreen && !document.fullscreenElement) {
          await document.documentElement.requestFullscreen();
        } else if (!fullscreen && document.fullscreenElement) {
          await document.exitFullscreen();
        }
      } catch {
        // Fullscreen may require user gesture or be restricted in embedded preview
      }
    },

    async openExternalUrl(url: string) {
      const trimmed = url.trim();
      if (!/^(https?:|mailto:)/i.test(trimmed)) return;
      window.open(trimmed, '_blank', 'noopener,noreferrer');
    },
  };
}
