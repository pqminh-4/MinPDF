import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { confirm as tauriConfirm, open, save } from '@tauri-apps/plugin-dialog';
import { readFile } from '@tauri-apps/plugin-fs';
import {
  PDFDict,
  PDFDocument,
  PDFInvalidObject,
  PDFName,
  PDFRef,
} from '@cantoo/pdf-lib';
import type { PdfMetadataInfo, PdfSecurityConfig, SystemFontFamily } from '@/types/pdf';
import type {
  OpenedPdfSource,
  PlatformBridge,
  RedactionRegionPayload,
  SaveResult,
} from './platformBridge';

function basename(filePath: string): string {
  const parts = filePath.split(/[\\/]/);
  return parts[parts.length - 1] || 'document.pdf';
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

/** Encodes a JSON object as UTF-8 Base64 for the `x-minpdf-params` Tauri binary IPC header */
function encodeHeaderParams(params: unknown): Record<string, string> {
  const json = JSON.stringify(params);
  const utf8Bytes = new TextEncoder().encode(json);
  let binary = '';
  for (let i = 0; i < utf8Bytes.length; i++) {
    binary += String.fromCharCode(utf8Bytes[i]);
  }
  return { 'x-minpdf-params': btoa(binary) };
}

function packBinaryBuffers(buffers: Uint8Array[]): Uint8Array {
  let total = 4;
  for (const b of buffers) total += 4 + b.byteLength;
  const out = new Uint8Array(total);
  const view = new DataView(out.buffer);
  view.setUint32(0, buffers.length, true);
  let offset = 4;
  for (const b of buffers) {
    view.setUint32(offset, b.byteLength, true);
    offset += 4;
    out.set(b, offset);
    offset += b.byteLength;
  }
  return out;
}

function unpackBinaryBuffers(raw: Uint8Array): Uint8Array[] {
  if (raw.byteLength < 4) return [];
  const view = new DataView(raw.buffer, raw.byteOffset, raw.byteLength);
  const count = view.getUint32(0, true);
  const results: Uint8Array[] = [];
  let offset = 4;
  for (let i = 0; i < count; i++) {
    if (offset + 4 > raw.byteLength) break;
    const len = view.getUint32(offset, true);
    offset += 4;
    if (offset + len > raw.byteLength) break;
    results.push(raw.slice(offset, offset + len));
    offset += len;
  }
  return results;
}

export function createTauriAdapter(): PlatformBridge {
  const readPdfFromPath = async (filePath: string): Promise<OpenedPdfSource> => {
    const buffer = await invoke<ArrayBuffer>('read_pdf_bytes', { path: filePath });
    return {
      name: basename(filePath),
      filePath,
      bytes: new Uint8Array(buffer),
      lastModified: Date.now(),
    };
  };

  return {
    isDesktop: true,

    async openPdfDialog(multiple = true): Promise<OpenedPdfSource[]> {
      const selected = await open({
        multiple,
        filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      });
      if (!selected) return [];
      const paths = Array.isArray(selected) ? selected : [selected];
      const results: OpenedPdfSource[] = [];
      for (const p of paths) {
        if (typeof p === 'string') {
          results.push(await readPdfFromPath(p));
        }
      }
      return results;
    },

    readPdfFromPath,

    async getStartupFiles(): Promise<string[]> {
      try {
        return await invoke<string[]>('get_cli_startup_files');
      } catch {
        return [];
      }
    },

    async savePdfInPlace(source, bytes): Promise<SaveResult> {
      if (!source.filePath) {
        return this.savePdfAs(source.name, bytes);
      }
      try {
        const written = await invoke<number>('save_pdf_atomic', bytes, {
          headers: encodeHeaderParams({ path: source.filePath }),
        });
        return {
          success: true,
          filePath: source.filePath,
          fileName: source.name,
          bytesWritten: written,
        };
      } catch (err) {
        return {
          success: false,
          error: err instanceof Error ? err.message : String(err),
        };
      }
    },

    async savePdfAs(defaultName, bytes): Promise<SaveResult> {
      const targetPath = await save({
        defaultPath: defaultName.endsWith('.pdf') ? defaultName : `${defaultName}.pdf`,
        filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      });
      if (!targetPath) {
        return { success: false, error: 'cancelled' };
      }
      const written = await invoke<number>('save_pdf_atomic', bytes, {
        headers: encodeHeaderParams({ path: targetPath }),
      });
      return {
        success: true,
        filePath: targetPath,
        fileName: basename(targetPath),
        bytesWritten: written,
      };
    },

    async saveBinaryFile(defaultName, bytes): Promise<boolean> {
      const ext = defaultName.includes('.') ? defaultName.split('.').pop() || '*' : '*';
      const targetPath = await save({
        defaultPath: defaultName,
        filters: [{ name: ext.toUpperCase(), extensions: [ext] }],
      });
      if (!targetPath) return false;
      await invoke<number>('save_pdf_atomic', bytes, {
        headers: encodeHeaderParams({ path: targetPath }),
      });
      return true;
    },

    async mergePdfsNative(fileBuffers: Uint8Array[]): Promise<Uint8Array> {
      const packed = packBinaryBuffers(fileBuffers);
      const result = await invoke<ArrayBuffer>('merge_pdfs_native', packed);
      return new Uint8Array(result);
    },

    async splitPdfNative(bytes: Uint8Array, ranges: number[][]): Promise<Uint8Array[]> {
      const result = await invoke<ArrayBuffer>('split_pdf_native', bytes, {
        headers: encodeHeaderParams({ ranges }),
      });
      return unpackBinaryBuffers(new Uint8Array(result));
    },

    async compressPdfNative(bytes, preset, password): Promise<Uint8Array> {
      // If PDF is encrypted, decrypt cleanly with pdf-lib before handing to Rust lopdf
      let working = bytes;
      if (password) {
        try {
          const doc = await PDFDocument.load(bytes, { password });
          working = new Uint8Array(await doc.save({ useObjectStreams: false }));
        } catch {
          // proceed with original bytes
        }
      }
      const result = await invoke<ArrayBuffer>('compress_pdf_native', working, {
        headers: encodeHeaderParams({ preset }),
      });
      return new Uint8Array(result);
    },

    async removeTextOperatorsInRect(bytes, pageNumber, pdfRect): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('remove_text_operators_in_rect', bytes, {
        headers: encodeHeaderParams({ page_number: pageNumber, rect: pdfRect }),
      });
      return new Uint8Array(result);
    },

    async sanitizeRedactedPdf(bytes, regions: RedactionRegionPayload[]): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('sanitize_redacted_pdf_native', bytes, {
        headers: encodeHeaderParams({ regions }),
      });
      return new Uint8Array(result);
    },

    async scrubMetadata(bytes, password): Promise<Uint8Array> {
      if (password) {
        const doc = await PDFDocument.load(bytes, { password });
        const wasEncrypted = stripEncryptionTrailer(doc);
        doc.setTitle('');
        doc.setAuthor('');
        doc.setSubject('');
        doc.setKeywords([]);
        doc.setCreator('');
        doc.setProducer('');
        doc.catalog.delete(PDFName.of('Metadata'));
        doc.catalog.delete(PDFName.of('PieceInfo'));
        if (wasEncrypted) {
          await doc.encrypt({ userPassword: password, ownerPassword: password });
        }
        return new Uint8Array(await doc.save({ useObjectStreams: true }));
      }
      const result = await invoke<ArrayBuffer>('scrub_pdf_metadata_native', bytes);
      return new Uint8Array(result);
    },

    async readMetadata(bytes, password): Promise<PdfMetadataInfo | null> {
      if (password) {
        try {
          const doc = await PDFDocument.load(bytes, { password });
          return {
            title: doc.getTitle() || '',
            author: doc.getAuthor() || '',
            subject: doc.getSubject() || '',
            keywords: doc.getKeywords() || '',
            creator: doc.getCreator() || '',
            producer: doc.getProducer() || '',
            isEncrypted: true,
            fileSizeBytes: bytes.byteLength,
          };
        } catch {
          return null;
        }
      }
      try {
        const dto = await invoke<PdfMetadataInfo>('read_pdf_metadata_native', bytes);
        return { ...dto, fileSizeBytes: bytes.byteLength };
      } catch {
        return null;
      }
    },

    async updateMetadata(bytes, meta, password): Promise<Uint8Array> {
      if (password) {
        const doc = await PDFDocument.load(bytes, { password });
        const wasEncrypted = stripEncryptionTrailer(doc);
        doc.setTitle(meta.title);
        doc.setAuthor(meta.author);
        doc.setSubject(meta.subject);
        doc.setKeywords(
          meta.keywords
            .split(',')
            .map((k) => k.trim())
            .filter(Boolean)
        );
        doc.setCreator(meta.creator || 'MinPDF');
        doc.setProducer(meta.producer || 'MinPDF Liquid Glass Obsidian');
        if (wasEncrypted) {
          await doc.encrypt({ userPassword: password, ownerPassword: password });
        }
        return new Uint8Array(await doc.save({ useObjectStreams: true }));
      }
      const result = await invoke<ArrayBuffer>('update_pdf_metadata_native', bytes, {
        headers: encodeHeaderParams({
          meta: {
            title: meta.title,
            author: meta.author,
            subject: meta.subject,
            keywords: meta.keywords,
            creator: meta.creator,
            producer: meta.producer,
          },
        }),
      });
      return new Uint8Array(result);
    },

    async encryptPdf(bytes, config: PdfSecurityConfig, currentPassword): Promise<Uint8Array> {
      const doc = await PDFDocument.load(
        bytes,
        currentPassword ? { password: currentPassword } : { ignoreEncryption: true }
      );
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
      const doc = await PDFDocument.load(
        bytes,
        currentPassword ? { password: currentPassword } : { ignoreEncryption: true }
      );
      stripEncryptionTrailer(doc);
      return new Uint8Array(await doc.save({ useObjectStreams: true }));
    },

    async onDesktopDrop(onDropPaths, onDragHover): Promise<() => void> {
      try {
        const unlisten = await getCurrentWindow().onDragDropEvent((event) => {
          const payload = event.payload;
          if (payload.type === 'enter' || payload.type === 'over') {
            onDragHover?.(true);
          } else if (payload.type === 'leave') {
            onDragHover?.(false);
          } else if (payload.type === 'drop') {
            onDragHover?.(false);
            const pdfs = (payload.paths || []).filter((p) =>
              p.toLowerCase().endsWith('.pdf')
            );
            if (pdfs.length > 0) {
              onDropPaths(pdfs);
            }
          }
        });
        return unlisten;
      } catch {
        return () => {};
      }
    },

    async onExternalOpenFiles(onOpenPaths): Promise<() => void> {
      try {
        const unlisten = await listen<string[]>('minpdf://open-files', (event) => {
          const pdfs = (event.payload || []).filter(
            (p) => typeof p === 'string' && p.toLowerCase().endsWith('.pdf')
          );
          if (pdfs.length > 0) {
            onOpenPaths(pdfs);
          }
        });
        return unlisten;
      } catch {
        return () => {};
      }
    },

    async listSystemFonts(): Promise<SystemFontFamily[]> {
      try {
        return await invoke<SystemFontFamily[]>('list_system_fonts');
      } catch {
        return [];
      }
    },

    async readSystemFontBytes(path: string): Promise<Uint8Array> {
      const buf = await invoke<ArrayBuffer>('read_system_font_bytes', { path });
      return new Uint8Array(buf);
    },

    async pickLocalFontFiles(): Promise<Array<{ name: string; bytes: Uint8Array }>> {
      const selected = await open({
        multiple: true,
        filters: [{ name: 'TrueType / OpenType Fonts', extensions: ['ttf', 'otf'] }],
      });
      if (!selected) return [];
      const paths = Array.isArray(selected) ? selected : [selected];
      const results: Array<{ name: string; bytes: Uint8Array }> = [];
      for (const p of paths) {
        try {
          const raw = await readFile(p);
          results.push({ name: basename(p), bytes: new Uint8Array(raw) });
        } catch {
          try {
            const buf = await invoke<ArrayBuffer>('read_user_font_bytes', { path: p });
            results.push({ name: basename(p), bytes: new Uint8Array(buf) });
          } catch {
            // Skip invalid/unreadable font file
          }
        }
      }
      return results;
    },

    async confirmDialog(message: string, title = 'MinPDF'): Promise<boolean> {
      try {
        return await tauriConfirm(message, { title, kind: 'warning' });
      } catch {
        return window.confirm(message);
      }
    },

    async onWindowCloseRequested(shouldAllowClose): Promise<() => void> {
      try {
        let promptOpen = false;
        const unlisten = await getCurrentWindow().onCloseRequested(async (event) => {
          if (promptOpen) {
            event.preventDefault();
            return;
          }
          promptOpen = true;
          try {
            const allow = await shouldAllowClose();
            if (!allow) {
              event.preventDefault();
            }
          } catch {
            // Never trap the user from closing the window if the check itself throws
          } finally {
            promptOpen = false;
          }
        });
        return unlisten;
      } catch {
        return () => {};
      }
    },

    async windowMinimize(): Promise<void> {
      await getCurrentWindow().minimize();
    },

    async windowToggleMaximize(): Promise<void> {
      await getCurrentWindow().toggleMaximize();
    },

    async windowClose(): Promise<void> {
      try {
        await getCurrentWindow().close();
      } catch {
        await getCurrentWindow().destroy();
      }
    },

    async windowStartDragging(): Promise<void> {
      await getCurrentWindow().startDragging();
    },

    async windowSetFullscreen(fullscreen: boolean): Promise<void> {
      await getCurrentWindow().setFullscreen(fullscreen);
    },
  };
}
