import * as pdfjsLib from 'pdfjs-dist';
import pdfWorkerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url';
import type { PDFDocumentProxy, TextItem } from 'pdfjs-dist/types/src/display/api';
import type {
  CustomBookmark,
  NormalizedRect,
  OcrPageResult,
  PageDescriptor,
  PdfAnnotation,
  SearchMatch,
  TextEditItem,
} from '@/types/pdf';

pdfjsLib.GlobalWorkerOptions.workerSrc = pdfWorkerUrl;

export interface PdfAttachmentItem {
  name: string;
  content: Uint8Array;
  description?: string;
}

export interface DetectedTextBlock {
  id: string;
  pageNumber: number;
  text: string;
  rect: NormalizedRect;
  fontSizePt: number;
  fontFamily: 'sans' | 'serif' | 'mono';
  bold: boolean;
  italic: boolean;
}

export interface NativeFormFieldOverlay {
  id: string;
  name: string;
  fieldType: 'Tx' | 'Btn' | 'Ch' | 'Sig';
  rect: NormalizedRect;
  value: string | boolean;
  options?: string[];
  multiLine?: boolean;
  checkBox?: boolean;
}

export interface PdfLinkOverlay {
  id: string;
  rect: NormalizedRect;
  url?: string;
  destPage?: number;
}

/** WeakMap cache of extracted text blocks per PDFDocumentProxy keyed by `${sourcePage}:${rotationDelta}` */
const textBlockCache = new WeakMap<PDFDocumentProxy, Map<string, DetectedTextBlock[]>>();

export async function loadPdfDocument(
  bytes: Uint8Array,
  password?: string
): Promise<PDFDocumentProxy> {
  // Always clone buffer because PDF.js transfers the underlying ArrayBuffer to worker
  const dataCopy = new Uint8Array(bytes.byteLength);
  dataCopy.set(bytes);
  const loadingTask = pdfjsLib.getDocument({
    data: dataCopy,
    password,
    cMapPacked: true,
    useSystemFonts: true,
  });
  return await loadingTask.promise;
}

export async function extractPageDescriptors(doc: PDFDocumentProxy): Promise<PageDescriptor[]> {
  const total = doc.numPages;
  if (total === 0) return [];
  // Fetch page 1 first, then fetch remaining pages in bounded parallel chunks (16 at a time)
  // for dramatically faster loading on 300-1000 page documents (`P1-06`).
  const descriptors: PageDescriptor[] = new Array(total);
  const chunkSize = 16;
  for (let start = 1; start <= total; start += chunkSize) {
    const end = Math.min(total, start + chunkSize - 1);
    const batch: Array<Promise<void>> = [];
    for (let i = start; i <= end; i++) {
      batch.push(
        doc.getPage(i).then((page) => {
          const viewport = page.getViewport({ scale: 1 });
          descriptors[i - 1] = {
            uid: crypto.randomUUID(),
            sourcePageIndex: i,
            rotationDelta: 0,
            widthPt: viewport.width,
            heightPt: viewport.height,
          };
        })
      );
    }
    await Promise.all(batch);
  }
  return descriptors;
}

export async function extractNativeBookmarks(doc: PDFDocumentProxy): Promise<CustomBookmark[]> {
  const outline = await doc.getOutline();
  if (!outline || outline.length === 0) return [];

  const convertNodes = async (
    nodes: Awaited<ReturnType<PDFDocumentProxy['getOutline']>>
  ): Promise<CustomBookmark[]> => {
    if (!nodes) return [];
    const result: CustomBookmark[] = [];
    for (const item of nodes) {
      let pageNumber = 1;
      try {
        let dest = item.dest;
        if (typeof dest === 'string') {
          dest = await doc.getDestination(dest);
        }
        if (Array.isArray(dest) && dest[0]) {
          const idx = await doc.getPageIndex(dest[0]);
          pageNumber = idx + 1;
        }
      } catch {
        pageNumber = 1;
      }
      result.push({
        id: crypto.randomUUID(),
        title: item.title || 'Untitled',
        pageNumber,
        children: await convertNodes(item.items),
        isNative: true,
      });
    }
    return result;
  };

  return convertNodes(outline);
}

/** Imports existing native PDF annotations (Highlight, Underline, StrikeOut, Squiggly, Text/FreeText, Stamp) for review in Annotations Dock */
export async function extractNativeAnnotations(
  doc: PDFDocumentProxy,
  pages: PageDescriptor[]
): Promise<PdfAnnotation[]> {
  const imported: PdfAnnotation[] = [];
  const maxScan = Math.min(doc.numPages, 150);

  for (let p = 1; p <= maxScan; p++) {
    try {
      const page = await doc.getPage(p);
      const viewport = page.getViewport({ scale: 1 });
      const annots = await page.getAnnotations();
      const pageDesc = pages[p - 1];

      for (const a of annots) {
        if (!a.rect) continue;
        const subtype = String(a.subtype || '');
        let kind: PdfAnnotation['kind'] | null = null;
        if (subtype === 'Highlight') kind = 'highlight';
        else if (subtype === 'Underline') kind = 'underline';
        else if (subtype === 'StrikeOut') kind = 'strikethrough';
        else if (subtype === 'Squiggly') kind = 'squiggly';
        else if (subtype === 'Text' || subtype === 'FreeText') kind = 'note';
        else if (subtype === 'Stamp') kind = 'stamp';
        else if (subtype === 'Ink') kind = 'ink';
        else if (subtype === 'Square') kind = 'rect';
        else if (subtype === 'Circle') kind = 'ellipse';
        if (!kind) continue;

        const [x1, y1, x2, y2] = viewport.convertToViewportRectangle(a.rect);
        const normRect: NormalizedRect = {
          x: Math.max(0, Math.min(x1, x2) / viewport.width),
          y: Math.max(0, Math.min(y1, y2) / viewport.height),
          width: Math.min(1, Math.abs(x2 - x1) / viewport.width),
          height: Math.min(1, Math.abs(y2 - y1) / viewport.height),
        };

        const colorArr = Array.isArray(a.color) ? a.color : null;
        const hex =
          colorArr && colorArr.length >= 3
            ? `#${colorArr
                .slice(0, 3)
                .map((v: number) => Math.max(0, Math.min(255, Math.round(v))).toString(16).padStart(2, '0'))
                .join('')}`
            : '#F59E0B';

        const textContent =
          (typeof a.contentsObj?.str === 'string' && a.contentsObj.str) ||
          (typeof a.contents === 'string' && a.contents) ||
          (typeof a.titleObj?.str === 'string' && a.titleObj.str) ||
          '';

        imported.push({
          id: `native_${p}_${a.id || crypto.randomUUID()}`,
          pageNumber: p,
          pageUid: pageDesc?.uid,
          kind,
          color: hex,
          opacity: 0.85,
          strokeWidth: 2,
          rect: normRect,
          rects:
            kind === 'highlight' ||
            kind === 'underline' ||
            kind === 'strikethrough' ||
            kind === 'squiggly'
              ? [normRect]
              : undefined,
          text: textContent || `[Native ${subtype}]`,
          author:
            (typeof a.titleObj?.str === 'string' && a.titleObj.str) ||
            (typeof a.title === 'string' && a.title) ||
            'PDF Author',
          createdAt: a.modificationDate || new Date().toISOString(),
          isNativeImported: true,
        });
      }
    } catch {
      // Skip pages with malformed annotation dictionaries
    }
  }
  return imported;
}

export async function extractAttachments(doc: PDFDocumentProxy): Promise<PdfAttachmentItem[]> {
  try {
    const attachments = await doc.getAttachments();
    if (!attachments) return [];
    return Object.entries(attachments).map(([name, rawInfo]) => {
      const info = rawInfo as { filename?: string; content: Uint8Array; description?: string };
      return {
        name: info.filename || name,
        content: info.content,
        description: info.description,
      };
    });
  } catch {
    return [];
  }
}

export async function extractPageLinks(
  doc: PDFDocumentProxy,
  sourcePageIndex: number,
  rotationDelta = 0
): Promise<PdfLinkOverlay[]> {
  try {
    const page = await doc.getPage(sourcePageIndex);
    const viewport = page.getViewport({
      scale: 1,
      rotation: (((page.rotate + rotationDelta) % 360) + 360) % 360,
    });
    const annotations = await page.getAnnotations();
    const links: PdfLinkOverlay[] = [];

    for (const annot of annotations) {
      if (annot.subtype !== 'Link' || !annot.rect) continue;
      const [x1, y1, x2, y2] = viewport.convertToViewportRectangle(annot.rect);
      const rect: NormalizedRect = {
        x: Math.max(0, Math.min(x1, x2) / viewport.width),
        y: Math.max(0, Math.min(y1, y2) / viewport.height),
        width: Math.min(1, Math.abs(x2 - x1) / viewport.width),
        height: Math.min(1, Math.abs(y2 - y1) / viewport.height),
      };

      let url: string | undefined = typeof annot.url === 'string' ? annot.url : undefined;
      if (url && !/^https?:\/\//i.test(url) && !/^mailto:/i.test(url)) {
        url = undefined; // Guard against javascript: or unsafe URI schemes
      }

      let destPage: number | undefined;
      if (!url && annot.dest) {
        try {
          let dest = annot.dest;
          if (typeof dest === 'string') {
            dest = await doc.getDestination(dest);
          }
          if (Array.isArray(dest) && dest[0]) {
            const idx = await doc.getPageIndex(dest[0]);
            destPage = idx + 1;
          }
        } catch {
          destPage = undefined;
        }
      }

      if (url || destPage) {
        links.push({
          id: annot.id || crypto.randomUUID(),
          rect,
          url,
          destPage,
        });
      }
    }
    return links;
  } catch {
    return [];
  }
}

export async function extractPageFormFields(
  doc: PDFDocumentProxy,
  sourcePageIndex: number,
  rotationDelta = 0
): Promise<NativeFormFieldOverlay[]> {
  const page = await doc.getPage(sourcePageIndex);
  const viewport = page.getViewport({
    scale: 1,
    rotation: (((page.rotate + rotationDelta) % 360) + 360) % 360,
  });
  const annotations = await page.getAnnotations();
  const fields: NativeFormFieldOverlay[] = [];

  for (const annot of annotations) {
    if (annot.subtype !== 'Widget' || !annot.rect) continue;
    const [x1, y1, x2, y2] = viewport.convertToViewportRectangle(annot.rect);
    const left = Math.min(x1, x2) / viewport.width;
    const top = Math.min(y1, y2) / viewport.height;
    const width = Math.abs(x2 - x1) / viewport.width;
    const height = Math.abs(y2 - y1) / viewport.height;
    const fieldType = (annot.fieldType || 'Tx') as NativeFormFieldOverlay['fieldType'];

    fields.push({
      id: annot.id || crypto.randomUUID(),
      name: annot.fieldName || `field_${fields.length + 1}`,
      fieldType,
      rect: { x: left, y: top, width, height },
      value: annot.checkBox
        ? annot.fieldValue === 'Yes' || annot.fieldValue === 'On' || Boolean(annot.fieldValue)
        : String(annot.fieldValue || ''),
      options: Array.isArray(annot.options)
        ? annot.options.map((o: { displayValue?: string; exportValue?: string }) =>
            String(o.displayValue ?? o.exportValue ?? '')
          )
        : undefined,
      multiLine: Boolean(annot.multiLine),
      checkBox: Boolean(annot.checkBox),
    });
  }
  return fields;
}

function classifyFont(fontName: string): {
  fontFamily: 'sans' | 'serif' | 'mono';
  bold: boolean;
  italic: boolean;
} {
  const lower = fontName.toLowerCase();
  const bold = lower.includes('bold') || lower.includes('bd') || lower.includes('700');
  const italic = lower.includes('italic') || lower.includes('oblique') || lower.includes('it');
  if (lower.includes('mono') || lower.includes('consol') || lower.includes('courier')) {
    return { fontFamily: 'mono', bold, italic };
  }
  if (lower.includes('serif') || lower.includes('times') || lower.includes('georgia')) {
    return { fontFamily: 'serif', bold, italic };
  }
  return { fontFamily: 'sans', bold, italic };
}

/**
 * Extracts grouped horizontal text lines with normalized 0..1 bounding boxes
 * using true geometric gap spacing (fixing intra-word kerning splits in Chrome/LaTeX/Vietnamese PDFs).
 */
export async function extractPageTextBlocks(
  doc: PDFDocumentProxy,
  sourcePageIndex: number,
  logicalPageNumber: number,
  rotationDelta = 0
): Promise<DetectedTextBlock[]> {
  let docMap = textBlockCache.get(doc);
  if (!docMap) {
    docMap = new Map();
    textBlockCache.set(doc, docMap);
  }
  const cacheKey = `${sourcePageIndex}:${((rotationDelta % 360) + 360) % 360}`;
  const cached = docMap.get(cacheKey);
  if (cached) {
    return cached.map((b, i) => ({
      ...b,
      id: `blk_${logicalPageNumber}_${i}`,
      pageNumber: logicalPageNumber,
    }));
  }

  const page = await doc.getPage(sourcePageIndex);
  const viewport = page.getViewport({
    scale: 1,
    rotation: (((page.rotate + rotationDelta) % 360) + 360) % 360,
  });
  const textContent = await page.getTextContent();

  interface RawSpan {
    text: string;
    x: number;
    y: number;
    w: number;
    h: number;
    fontSize: number;
    fontName: string;
  }

  const rawSpans: RawSpan[] = [];
  for (const raw of textContent.items) {
    const item = raw as TextItem;
    if (!item.str || !item.str.trim()) continue;
    const tx = pdfjsLib.Util.transform(viewport.transform, item.transform);
    const fontHeight = Math.hypot(tx[2], tx[3]) || Math.abs(item.height) || 12;
    const widthPx =
      item.width > 0 ? item.width * viewport.scale : fontHeight * 0.45 * item.str.length;
    const x = tx[4];
    const y = tx[5] - fontHeight * 0.85;
    rawSpans.push({
      text: item.str,
      x,
      y,
      w: widthPx,
      h: fontHeight * 1.18,
      fontSize: Math.max(7, Math.min(72, Math.round(fontHeight * 10) / 10)),
      fontName: item.fontName || '',
    });
  }

  // Group spans on the same baseline line
  rawSpans.sort((a, b) => (Math.abs(a.y - b.y) < 4 ? a.x - b.x : a.y - b.y));
  const lines: RawSpan[][] = [];
  for (const span of rawSpans) {
    const lastLine = lines[lines.length - 1];
    if (
      lastLine &&
      Math.abs(lastLine[0].y - span.y) < Math.max(lastLine[0].h, span.h) * 0.45 &&
      span.x - (lastLine[lastLine.length - 1].x + lastLine[lastLine.length - 1].w) <
        span.fontSize * 2.5
    ) {
      lastLine.push(span);
    } else {
      lines.push([span]);
    }
  }

  const result = lines.map((line, idx) => {
    const minX = Math.min(...line.map((s) => s.x));
    const minY = Math.min(...line.map((s) => s.y));
    const maxX = Math.max(...line.map((s) => s.x + s.w));
    const maxY = Math.max(...line.map((s) => s.y + s.h));

    // Only insert a space between consecutive spans when horizontal gap exceeds kerning threshold
    let combined = '';
    for (let i = 0; i < line.length; i++) {
      const curr = line[i];
      if (i > 0) {
        const prev = line[i - 1];
        const gap = curr.x - (prev.x + prev.w);
        const alreadySpaced = combined.endsWith(' ') || curr.text.startsWith(' ');
        if (!alreadySpaced && gap > Math.min(prev.fontSize, curr.fontSize) * 0.18) {
          combined += ' ';
        }
      }
      combined += curr.text;
    }
    const combinedText = combined.replace(/\s+/g, ' ').trim();
    const primary = line[0];
    const fontMeta = classifyFont(primary.fontName);

    return {
      id: `blk_${logicalPageNumber}_${idx}`,
      pageNumber: logicalPageNumber,
      text: combinedText,
      rect: {
        x: Math.max(0, minX / viewport.width),
        y: Math.max(0, minY / viewport.height),
        width: Math.min(1, Math.max(0.02, (maxX - minX) / viewport.width)),
        height: Math.min(1, Math.max(0.014, (maxY - minY) / viewport.height)),
      },
      fontSizePt: primary.fontSize,
      ...fontMeta,
    };
  });

  docMap.set(cacheKey, result);
  return result;
}

export interface SearchDocumentResult {
  matches: SearchMatch[];
  regexError: string | null;
}

export async function searchInDocument(
  doc: PDFDocumentProxy,
  pages: PageDescriptor[],
  query: string,
  options: {
    caseSensitive: boolean;
    wholeWord: boolean;
    regex: boolean;
    ocrLayers?: Record<number, OcrPageResult>;
    textEdits?: TextEditItem[];
    signal?: AbortSignal;
  }
): Promise<SearchDocumentResult> {
  const trimmed = query.trim();
  if (!trimmed) return { matches: [], regexError: null };

  // P1-04: Reject overly long regex patterns to mitigate ReDoS backtracking
  if (options.regex && trimmed.length > 200) {
    return {
      matches: [],
      regexError: 'Regex pattern too long (max 200 characters).',
    };
  }

  let matcher: RegExp;
  try {
    const pattern = options.regex
      ? trimmed
      : trimmed.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    // P1-04: True Unicode word boundaries so Vietnamese diacritics ("điều", "hợp", "ảnh") match reliably
    const wrapped = options.wholeWord
      ? `(?<![\\p{L}\\p{N}_])(?:${pattern})(?![\\p{L}\\p{N}_])`
      : pattern;
    matcher = new RegExp(wrapped, options.caseSensitive ? 'gu' : 'giu');
  } catch (err) {
    return {
      matches: [],
      regexError: err instanceof Error ? err.message : 'Invalid regular expression',
    };
  }

  const matches: SearchMatch[] = [];
  const activePages = pages.filter((p) => !p.deleted);
  const MAX_TOTAL_MATCHES = 2000;
  const searchStartedAt = Date.now();

  const runOnBlock = (
    text: string,
    rect: NormalizedRect,
    logicalPage: number,
    source: 'pdf' | 'ocr' | 'textEdit',
    counter: { value: number }
  ) => {
    if (matches.length >= MAX_TOTAL_MATCHES) return;
    matcher.lastIndex = 0;
    let m: RegExpExecArray | null;
    let iterCount = 0;
    while ((m = matcher.exec(text)) !== null) {
      if (++iterCount > 250 || matches.length >= MAX_TOTAL_MATCHES) break;
      if (m[0].length === 0) {
        matcher.lastIndex++;
        continue;
      }
      const startRatio = m.index / Math.max(1, text.length);
      const widthRatio = m[0].length / Math.max(1, text.length);
      const highlightRect: NormalizedRect = {
        x: rect.x + rect.width * startRatio,
        y: rect.y,
        width: Math.max(0.012, rect.width * widthRatio),
        height: rect.height,
      };
      const snippetStart = Math.max(0, m.index - 28);
      const snippetEnd = Math.min(text.length, m.index + m[0].length + 34);
      matches.push({
        id: `match_${source}_${logicalPage}_${counter.value}_${m.index}`,
        pageNumber: logicalPage,
        matchIndexInPage: counter.value++,
        text: m[0],
        snippet:
          (snippetStart > 0 ? '…' : '') +
          text.slice(snippetStart, snippetEnd) +
          (snippetEnd < text.length ? '…' : ''),
        rects: [highlightRect],
        source,
      });
    }
  };

  for (let i = 0; i < activePages.length; i++) {
    if (options.signal?.aborted) break;
    if (matches.length >= MAX_TOTAL_MATCHES) break;
    // Time-budget guard against pathological regex backtracking on huge documents
    if (options.regex && Date.now() - searchStartedAt > 4000) break;
    const desc = activePages[i];
    const logicalPage = i + 1;
    const counter = { value: 0 };

    // 1. Native PDF text blocks
    if (desc.sourcePageIndex) {
      const blocks = await extractPageTextBlocks(
        doc,
        desc.sourcePageIndex,
        logicalPage,
        desc.rotationDelta
      );
      for (const block of blocks) {
        runOnBlock(block.text, block.rect, logicalPage, 'pdf', counter);
      }
    }

    // 2. Embedded OCR layers (searchable scanned pages)
    const ocrPage = options.ocrLayers?.[logicalPage];
    if (ocrPage && ocrPage.words.length > 0) {
      // Group OCR words by approximate vertical line for multi-word search
      const sorted = [...ocrPage.words].sort((a, b) =>
        Math.abs(a.bbox.y - b.bbox.y) < 0.015 ? a.bbox.x - b.bbox.x : a.bbox.y - b.bbox.y
      );
      const ocrLines: typeof sorted[] = [];
      for (const w of sorted) {
        const last = ocrLines[ocrLines.length - 1];
        if (last && Math.abs(last[0].bbox.y - w.bbox.y) < Math.max(last[0].bbox.height, w.bbox.height) * 0.7) {
          last.push(w);
        } else {
          ocrLines.push([w]);
        }
      }
      for (const line of ocrLines) {
        const text = line.map((w) => w.text).join(' ');
        const minX = Math.min(...line.map((w) => w.bbox.x));
        const minY = Math.min(...line.map((w) => w.bbox.y));
        const maxX = Math.max(...line.map((w) => w.bbox.x + w.bbox.width));
        const maxY = Math.max(...line.map((w) => w.bbox.y + w.bbox.height));
        runOnBlock(
          text,
          { x: minX, y: minY, width: Math.max(0.01, maxX - minX), height: Math.max(0.01, maxY - minY) },
          logicalPage,
          'ocr',
          counter
        );
      }
    } else if (ocrPage && ocrPage.text?.trim()) {
      runOnBlock(
        ocrPage.text,
        { x: 0.05, y: 0.05, width: 0.9, height: 0.04 },
        logicalPage,
        'ocr',
        counter
      );
    }

    // 3. Newly added / edited TextEdit boxes
    if (options.textEdits) {
      for (const te of options.textEdits) {
        if (te.pageNumber !== logicalPage || !te.text) continue;
        runOnBlock(te.text, te.rect, logicalPage, 'textEdit', counter);
      }
    }
  }

  return { matches, regexError: null };
}

export async function extractFullDocumentMarkdown(
  doc: PDFDocumentProxy,
  pages: PageDescriptor[]
): Promise<{ markdown: string; plainText: string; html: string }> {
  const activePages = pages.filter((p) => !p.deleted);
  const mdChunks: string[] = [];
  const txtChunks: string[] = [];
  const htmlChunks: string[] = [
    '<!doctype html><html lang="vi"><head><meta charset="utf-8"><style>body{font-family:system-ui,sans-serif;max-width:860px;margin:2rem auto;line-height:1.65;color:#1e293b}h2{border-bottom:1px solid #cbd5e1;padding-bottom:.3rem}</style></head><body>',
  ];

  for (let i = 0; i < activePages.length; i++) {
    const desc = activePages[i];
    if (!desc.sourcePageIndex) continue;
    const blocks = await extractPageTextBlocks(
      doc,
      desc.sourcePageIndex,
      i + 1,
      desc.rotationDelta
    );
    mdChunks.push(`## Trang ${i + 1}\n`);
    txtChunks.push(`--- Trang ${i + 1} ---\n`);
    htmlChunks.push(`<section><h2>Trang ${i + 1}</h2>`);

    for (const b of blocks) {
      const escaped = b.text
        .replace(/&/g, '&amp;')
        .replace(/</g, '&lt;')
        .replace(/>/g, '&gt;');
      if (b.fontSizePt >= 17) {
        mdChunks.push(`### ${b.text}\n`);
        htmlChunks.push(`<h3>${escaped}</h3>`);
      } else {
        mdChunks.push(`${b.text}\n`);
        htmlChunks.push(`<p>${escaped}</p>`);
      }
      txtChunks.push(`${b.text}\n`);
    }
    mdChunks.push('\n');
    txtChunks.push('\n');
    htmlChunks.push('</section>');
  }

  htmlChunks.push('</body></html>');
  return {
    markdown: mdChunks.join('\n').trim(),
    plainText: txtChunks.join('\n').trim(),
    html: htmlChunks.join('\n'),
  };
}
