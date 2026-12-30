import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';
import { loadPdfDocument } from '@/services/pdf/pdfRenderService';
import { registerTabCloseListener } from '@/stores/useWorkspaceStore';

/**
 * Tab-scoped cache for inserted external PDF proxies (`P1-06`).
 * Guarantees every `PDFDocumentProxy` created for `externalPdfBase64` pages is shared
 * across `PdfPageSurface`, `LazyPdfThumbnail`, and `PresentationStage`, and cleanly
 * destroyed when the owning tab closes or reloads.
 */
const tabExternalProxies = new Map<string, Map<string, Promise<PDFDocumentProxy>>>();

function base64Key(b64: string): string {
  return `${b64.length}:${b64.slice(0, 40)}:${b64.slice(-24)}`;
}

export function getOrLoadExternalPdfProxy(
  tabId: string,
  base64: string
): Promise<PDFDocumentProxy> {
  let tabMap = tabExternalProxies.get(tabId);
  if (!tabMap) {
    tabMap = new Map();
    tabExternalProxies.set(tabId, tabMap);
  }
  const key = base64Key(base64);
  const existing = tabMap.get(key);
  if (existing) return existing;

  const promise = (async () => {
    const bin = atob(base64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return loadPdfDocument(bytes);
  })();

  // Evict rejected promise so retries are possible
  promise.catch(() => {
    tabMap?.delete(key);
  });

  tabMap.set(key, promise);
  return promise;
}

export function releaseExternalProxiesForTab(tabId: string): void {
  const tabMap = tabExternalProxies.get(tabId);
  if (!tabMap) return;
  tabExternalProxies.delete(tabId);
  for (const promise of tabMap.values()) {
    promise
      .then((doc) => doc.destroy().catch(() => {}))
      .catch(() => {});
  }
}

registerTabCloseListener((tabId) => {
  releaseExternalProxiesForTab(tabId);
});
