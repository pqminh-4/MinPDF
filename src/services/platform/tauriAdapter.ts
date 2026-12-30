import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { confirm as tauriConfirm } from '@tauri-apps/plugin-dialog';
import { openUrl as tauriOpenUrl } from '@tauri-apps/plugin-opener';
import type { PdfMetadataInfo, PdfSecurityConfig, SystemFontFamily } from '@/types/pdf';
import type {
  NativeCertInfoDto,
  NativeGeneratedPkcs12Payload,
  NativeGeneratePkcs12Params,
  NativeIncrementalSignRequest,
  NativeInspectedPdfSignature,
  NativeInteractiveAnnotationDto,
  NativePdfEncryptionInfo,
  NativePreparedSigPayload,
  NativeSignPdfPkcs12Request,
  OpenedPdfSource,
  PlatformBridge,
  RedactionRegionPayload,
  SaveResult,
  WinRtOcrEnvInfo,
  WinRtOcrPageResult,
} from './platformBridge';

function basename(filePath: string): string {
  const parts = filePath.split(/[\\/]/);
  return parts[parts.length - 1] || 'document.pdf';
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
    const [buffer, mtime] = await Promise.all([
      invoke<ArrayBuffer>('read_pdf_bytes', { path: filePath }),
      invoke<number | null>('stat_file_mtime', { path: filePath }).catch(() => null),
    ]);
    return {
      name: basename(filePath),
      filePath,
      bytes: new Uint8Array(buffer),
      lastModified: mtime ?? Date.now(),
    };
  };

  const statFileMtime = async (filePath: string): Promise<number | null> => {
    try {
      return await invoke<number | null>('stat_file_mtime', { path: filePath });
    } catch {
      return null;
    }
  };

  const inspectEncryption = async (bytes: Uint8Array): Promise<NativePdfEncryptionInfo | null> => {
    try {
      return await invoke<NativePdfEncryptionInfo>('inspect_encryption_native', bytes);
    } catch {
      return null;
    }
  };

  return {
    isDesktop: true,

    async openPdfDialog(multiple = true): Promise<OpenedPdfSource[]> {
      const paths = await invoke<string[]>('pick_open_pdf_paths', { multiple });
      if (!paths || paths.length === 0) return [];
      const results: OpenedPdfSource[] = [];
      for (const p of paths) {
        results.push(await readPdfFromPath(p));
      }
      return results;
    },

    readPdfFromPath,
    statFileMtime,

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
      try {
        const targetPath = await invoke<string | null>('pick_save_pdf_path', {
          defaultName: defaultName.endsWith('.pdf') ? defaultName : `${defaultName}.pdf`,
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
      } catch (err) {
        return {
          success: false,
          error: err instanceof Error ? err.message : String(err),
        };
      }
    },

    async saveBinaryFile(defaultName, bytes): Promise<boolean> {
      const ext = defaultName.includes('.') ? defaultName.split('.').pop() || 'txt' : 'txt';
      const targetPath = await invoke<string | null>('pick_save_export_path', {
        defaultName,
        extension: ext,
      });
      if (!targetPath) return false;
      await invoke<number>('save_exported_file', bytes, {
        headers: encodeHeaderParams({ path: targetPath }),
      });
      return true;
    },

    async mergePdfsNative(
      fileBuffers: Uint8Array[],
      passwords?: Array<string | null>
    ): Promise<Uint8Array> {
      const packed = packBinaryBuffers(fileBuffers);
      const result = await invoke<ArrayBuffer>('merge_pdfs_native', packed, {
        headers: encodeHeaderParams({ passwords: passwords ?? [] }),
      });
      return new Uint8Array(result);
    },

    async splitPdfNative(
      bytes: Uint8Array,
      ranges: number[][],
      password?: string
    ): Promise<Uint8Array[]> {
      const result = await invoke<ArrayBuffer>('split_pdf_native', bytes, {
        headers: encodeHeaderParams({ ranges, password: password ?? null }),
      });
      return unpackBinaryBuffers(new Uint8Array(result));
    },

    async compressPdfNative(bytes, preset, password): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('compress_pdf_native', bytes, {
        headers: encodeHeaderParams({ preset, password: password ?? null }),
      });
      return new Uint8Array(result);
    },

    async removeTextOperatorsInRect(bytes, pageNumber, pdfRect, password): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('remove_text_operators_in_rect', bytes, {
        headers: encodeHeaderParams({
          page_number: pageNumber,
          rect: pdfRect,
          password: password ?? null,
        }),
      });
      return new Uint8Array(result);
    },

    async sanitizeRedactedPdf(
      bytes,
      regions: RedactionRegionPayload[],
      password?: string
    ): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('sanitize_redacted_pdf_native', bytes, {
        headers: encodeHeaderParams({ regions, password: password ?? null }),
      });
      return new Uint8Array(result);
    },

    async scrubMetadata(bytes, password): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('scrub_pdf_metadata_native', bytes, {
        headers: encodeHeaderParams({ password: password ?? null }),
      });
      return new Uint8Array(result);
    },

    async readMetadata(bytes, password): Promise<PdfMetadataInfo | null> {
      try {
        const [dto, encInfo] = await Promise.all([
          invoke<PdfMetadataInfo>('read_pdf_metadata_native', bytes, {
            headers: encodeHeaderParams({ password: password ?? null }),
          }),
          inspectEncryption(bytes),
        ]);
        return {
          ...dto,
          isEncrypted: encInfo ? encInfo.isEncrypted : Boolean(password),
          fileSizeBytes: bytes.byteLength,
        };
      } catch {
        return null;
      }
    },

    async updateMetadata(bytes, meta, password): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('update_pdf_metadata_native', bytes, {
        headers: encodeHeaderParams({
          meta: {
            title: meta.title ?? '',
            author: meta.author ?? '',
            subject: meta.subject ?? '',
            keywords: meta.keywords ?? '',
            creator: meta.creator ?? '',
            producer: meta.producer ?? '',
          },
          password: password ?? null,
        }),
      });
      return new Uint8Array(result);
    },

    async encryptPdf(bytes, config: PdfSecurityConfig, currentPassword): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('encrypt_pdf_native', bytes, {
        headers: encodeHeaderParams({
          userPassword: config.userPassword || '',
          ownerPassword: config.ownerPassword || config.userPassword || 'minpdf-owner',
          permissions: {
            print: config.allowPrint,
            highResPrint: config.allowPrint,
            modify: config.allowModify,
            copy: config.allowCopy,
            annotate: config.allowAnnotate,
            fillForms: config.allowAnnotate,
            extractAccessibility: true,
            assemble: config.allowModify,
          },
          currentPassword: currentPassword ?? null,
        }),
      });
      return new Uint8Array(result);
    },

    async decryptPdf(bytes, currentPassword): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('decrypt_pdf_native', bytes, {
        headers: encodeHeaderParams({ password: currentPassword ?? null }),
      });
      return new Uint8Array(result);
    },

    inspectEncryption,

    async readAnnotationsNative(
      bytes: Uint8Array,
      password?: string
    ): Promise<NativeInteractiveAnnotationDto[] | null> {
      try {
        return await invoke<NativeInteractiveAnnotationDto[]>('read_annotations_native', bytes, {
          headers: encodeHeaderParams({ password: password ?? null }),
        });
      } catch {
        return null;
      }
    },

    async applyAnnotationsNative(
      bytes: Uint8Array,
      annotations: NativeInteractiveAnnotationDto[],
      deletedNativeAnnotIds: number[],
      password?: string
    ): Promise<Uint8Array | null> {
      const result = await invoke<ArrayBuffer>('apply_interactive_annotations_native', bytes, {
        headers: encodeHeaderParams({
          annotations,
          deletedNativeAnnotIds,
          password: password ?? null,
        }),
      });
      return new Uint8Array(result);
    },

    async parsePkcs12Native(
      p12Bytes: Uint8Array,
      password: string
    ): Promise<NativeCertInfoDto | null> {
      return await invoke<NativeCertInfoDto>('parse_pkcs12_native', p12Bytes, {
        headers: encodeHeaderParams({ password }),
      });
    },

    async generatePkcs12Native(
      params: NativeGeneratePkcs12Params
    ): Promise<NativeGeneratedPkcs12Payload | null> {
      return await invoke<NativeGeneratedPkcs12Payload>('generate_pkcs12_native', { params });
    },

    async signPdfWithPkcs12Native(
      pdfBytes: Uint8Array,
      p12Bytes: Uint8Array,
      request: NativeSignPdfPkcs12Request
    ): Promise<Uint8Array | null> {
      const packed = packBinaryBuffers([pdfBytes, p12Bytes]);
      const result = await invoke<ArrayBuffer>('sign_pdf_pkcs12_native', packed, {
        headers: encodeHeaderParams(request),
      });
      return new Uint8Array(result);
    },

    async prepareSignatureNative(
      bytes: Uint8Array,
      request: NativeIncrementalSignRequest
    ): Promise<NativePreparedSigPayload | null> {
      return await invoke<NativePreparedSigPayload>('prepare_signature_native', bytes, {
        headers: encodeHeaderParams(request),
      });
    },

    async finalizeSignatureNative(
      preparedPdfBytes: Uint8Array,
      contentsHexOffset: number,
      contentsHexLen: number,
      cmsDerHex: string
    ): Promise<Uint8Array> {
      const result = await invoke<ArrayBuffer>('finalize_signature_native', preparedPdfBytes, {
        headers: encodeHeaderParams({
          contents_hex_offset: contentsHexOffset,
          contents_hex_len: contentsHexLen,
          cms_der_hex: cmsDerHex,
        }),
      });
      return new Uint8Array(result);
    },

    async inspectSignaturesNative(
      bytes: Uint8Array,
      password?: string
    ): Promise<NativeInspectedPdfSignature[] | null> {
      try {
        return await invoke<NativeInspectedPdfSignature[]>('inspect_signatures_native', bytes, {
          headers: encodeHeaderParams({ password: password ?? null }),
        });
      } catch {
        return null;
      }
    },

    async inspectWinRtOcrEnv(): Promise<WinRtOcrEnvInfo> {
      try {
        return await invoke<WinRtOcrEnvInfo>('inspect_winrt_ocr_env');
      } catch {
        return { available: false, languages: [], hasVietnamese: false, hasEnglish: false };
      }
    },

    async recognizePageWinRtOcr(
      rgbaBytes: Uint8Array,
      params: { pageNumber: number; width: number; height: number; language: string }
    ): Promise<WinRtOcrPageResult | null> {
      return await invoke<WinRtOcrPageResult>('recognize_page_winrt_ocr', rgbaBytes, {
        headers: encodeHeaderParams(params),
      });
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
      const paths = await invoke<string[]>('pick_user_font_paths');
      if (!paths || paths.length === 0) return [];
      const results: Array<{ name: string; bytes: Uint8Array }> = [];
      for (const p of paths) {
        try {
          const buf = await invoke<ArrayBuffer>('read_user_font_bytes', { path: p });
          results.push({ name: basename(p), bytes: new Uint8Array(buf) });
        } catch {
          // Skip invalid/unreadable font file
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

    async windowIsMaximized(): Promise<boolean> {
      try {
        return await getCurrentWindow().isMaximized();
      } catch {
        return false;
      }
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

    async openExternalUrl(url: string): Promise<void> {
      const trimmed = url.trim();
      if (!/^(https?:|mailto:)/i.test(trimmed)) return;
      await tauriOpenUrl(trimmed);
    },
  };
}
