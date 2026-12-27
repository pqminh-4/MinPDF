import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { PDFDocument } from '@cantoo/pdf-lib';
import * as fontkit from 'fontkit';
import {
  applyTextTransform,
  computePolygonAreaPt2,
  computePolylineLengthPt,
  formatMeasurementLabel,
  pointsToSmoothSvgPath,
  pointsToUnit,
  removeWhiteBackgroundFromImageData,
} from '@/utils/measurementUtils';
import {
  hexToRgb,
  parsePageRange,
  serializeEditedPdf,
} from '@/services/pdf/pdfSerializer';
import { generateInteractiveSamplePdf } from '@/services/pdf/samplePdfGenerator';
import {
  generateSelfSignedPkcs12Async,
  parsePkcs12CertificateAsync,
  signPdfWithPkcs12,
  verifyPdfDigitalSignaturesAsync,
} from '@/services/pdf/digitalSignatureService';
import { canUseWinRtForLanguage } from '@/services/ocr/ocrService';
import { createEmptyEdits, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { createWebAdapter } from '@/services/platform/webAdapter';

describe('MinPDF Geometry & Image Processing Utils', () => {
  it('converts PDF points to mm, cm, and inches accurately', () => {
    expect(pointsToUnit(72, 'in')).toBeCloseTo(1, 5);
    expect(pointsToUnit(72, 'mm')).toBeCloseTo(25.4, 4);
    expect(pointsToUnit(72, 'cm')).toBeCloseTo(2.54, 4);
  });

  it('calculates polyline distance and Shoelace polygon area correctly', () => {
    const linePts = [
      { x: 0, y: 0 },
      { x: 0.5, y: 0 },
    ];
    expect(computePolylineLengthPt(linePts, 200, 400)).toBeCloseTo(100, 4);

    // 100pt x 100pt square on a 200pt x 200pt page
    const square = [
      { x: 0, y: 0 },
      { x: 0.5, y: 0 },
      { x: 0.5, y: 0.5 },
      { x: 0, y: 0.5 },
    ];
    expect(computePolygonAreaPt2(square, 200, 200)).toBeCloseTo(10000, 4);

    const formatted = formatMeasurementLabel('area', square, 72, 72, 'in', 1);
    expect(formatted.value).toBeCloseTo(0.25, 3);
    expect(formatted.formatted).toContain('in²');
  });

  it('generates smooth quadratic SVG path strings from ink points', () => {
    const path = pointsToSmoothSvgPath(
      [
        { x: 0.1, y: 0.2 },
        { x: 0.3, y: 0.4 },
        { x: 0.6, y: 0.5 },
      ],
      100,
      200
    );
    expect(path.startsWith('M 10.0 40.0')).toBe(true);
    expect(path).toContain('Q 30.0 80.0');
  });

  it('transforms Vietnamese text casing accurately', () => {
    expect(applyTextTransform('hợp đồng thiết kế', 'uppercase')).toBe('HỢP ĐỒNG THIẾT KẾ');
    expect(applyTextTransform('HỢP ĐỒNG', 'lowercase')).toBe('hợp đồng');
    expect(applyTextTransform('minpdf studio', 'capitalize')).toBe('Minpdf Studio');
  });

  it('strips white paper background while preserving dark signature ink', () => {
    const fakeImageData = {
      width: 2,
      height: 1,
      data: new Uint8ClampedArray([
        255, 255, 255, 255, // pure white paper -> alpha 0
        15, 23, 42, 255, // dark obsidian ink -> alpha 255
      ]),
    } as ImageData;
    const processed = removeWhiteBackgroundFromImageData(fakeImageData, 220);
    expect(processed.data[3]).toBe(0);
    expect(processed.data[7]).toBe(255);
  });
});

describe('MinPDF Serialization, Forms, Redaction & Encryption', () => {
  it('parses page ranges and hex colors reliably', () => {
    const range = parsePageRange('1-2, 5', 6);
    expect(Array.from(range)).toEqual([1, 2, 5]);
    const color = hexToRgb('#22D3EE');
    expect(color.red).toBeCloseTo(34 / 255, 3);
    expect(color.green).toBeCloseTo(211 / 255, 3);
    expect(color.blue).toBeCloseTo(238 / 255, 3);
  });

  it('generates interactive sample PDF and serializes comprehensive edits cleanly', async () => {
    const sampleBytes = await generateInteractiveSamplePdf();
    const initialDoc = await PDFDocument.load(sampleBytes);
    expect(initialDoc.getPageCount()).toBe(3);

    const pages = [
      { uid: 'p1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595.28, heightPt: 841.89 },
      { uid: 'p2', sourcePageIndex: 2, rotationDelta: 90, widthPt: 595.28, heightPt: 841.89 },
      { uid: 'p3', sourcePageIndex: 3, rotationDelta: 0, widthPt: 595.28, heightPt: 841.89 },
      { uid: 'p4', sourcePageIndex: null, rotationDelta: 0, widthPt: 595.28, heightPt: 841.89 },
    ];
    const edits = createEmptyEdits(pages, { title: 'MinPDF Serialized Verification' });

    edits.annotations.push({
      id: 'ann1',
      pageNumber: 1,
      kind: 'highlight',
      color: '#22D3EE',
      opacity: 0.35,
      strokeWidth: 2,
      rects: [{ x: 0.1, y: 0.2, width: 0.4, height: 0.03 }],
      text: 'Highlighted clause',
      author: 'QA',
      createdAt: new Date().toISOString(),
    });

    edits.textEdits.push({
      id: 'txt1',
      pageNumber: 1,
      isReplacement: true,
      originalText: 'Old line',
      text: 'Phụ lục Hợp đồng Mới',
      rect: { x: 0.1, y: 0.3, width: 0.4, height: 0.04 },
      fontFamily: 'sans',
      fontSize: 12,
      bold: true,
      italic: false,
      underline: true,
      strikethrough: true,
      color: '#0F172A',
      backgroundColor: '#FFFFFF',
      borderColor: '#22D3EE',
      borderWidth: 1,
      padding: 4,
      opacity: 0.95,
      rotation: 5,
      align: 'center',
      lineHeight: 1.35,
      letterSpacing: 1,
      textTransform: 'uppercase',
    });

    edits.formFields.push({
      id: 'fld1',
      pageNumber: 4,
      type: 'text',
      name: 'custom_signer',
      rect: { x: 0.1, y: 0.1, width: 0.3, height: 0.05 },
      value: 'MinPDF QA',
    });

    edits.watermark.enabled = true;
    edits.watermark.text = 'OBSIDIAN VERIFIED';
    edits.headerFooter.enabled = true;
    edits.crops[1] = { pageNumber: 1, top: 0.04, right: 0.04, bottom: 0.04, left: 0.04 };
    edits.redactions.push({
      id: 'red1',
      pageNumber: 1,
      rect: { x: 0.1, y: 0.5, width: 0.35, height: 0.04 },
      overlayText: '[REDACTED]',
      fillColor: '#05070D',
      textColor: '#E2E8F0',
    });

    const outBytes = await serializeEditedPdf(sampleBytes, edits, {
      applyRedactionsPermanently: true,
    });
    const reloaded = await PDFDocument.load(outBytes);
    expect(reloaded.getPageCount()).toBe(4);
    expect(reloaded.getPage(1).getRotation().angle).toBe(90);

    // Verify web adapter encryption & merge/split fallback
    const web = createWebAdapter();
    const merged = await web.mergePdfsNative([sampleBytes, sampleBytes]);
    expect((await PDFDocument.load(merged)).getPageCount()).toBe(6);

    const splits = await web.splitPdfNative(merged, [
      [1, 2],
      [4, 5, 6],
    ]);
    expect(splits.length).toBe(2);
    expect((await PDFDocument.load(splits[0])).getPageCount()).toBe(2);
    expect((await PDFDocument.load(splits[1])).getPageCount()).toBe(3);

    const encrypted = await web.encryptPdf(sampleBytes, {
      userPassword: 'secret',
      ownerPassword: 'owner',
      allowPrint: true,
      allowCopy: false,
      allowModify: false,
      allowAnnotate: true,
    });
    expect(encrypted.byteLength).toBeGreaterThan(100);
  });

  it('embeds bundled Vietnamese Unicode TTF font with subsetting without crashing', async () => {
    const fontPath = path.resolve(process.cwd(), 'public/fonts/sans-regular.ttf');
    const fontBytes = fs.readFileSync(fontPath);
    const doc = await PDFDocument.create();
    doc.registerFontkit(fontkit as unknown as Parameters<PDFDocument['registerFontkit']>[0]);
    const font = await doc.embedFont(fontBytes, { subset: true });
    const page = doc.addPage([595, 842]);
    page.drawText('HỒ SƠ KỸ THUẬT & HỢP ĐỒNG — Nguyễn Minh Khôi (đ, ă, â, ê, ô, ơ, ư)', {
      x: 40,
      y: 760,
      size: 14,
      font,
    });
    const out = await doc.save();
    expect(out.byteLength).toBeGreaterThan(2000);
    expect(out.byteLength).toBeLessThan(80000);
  });
});

describe('MinPDF Workspace Store (Tabs, Undo/Redo, Split-View, i18n)', () => {
  it('supports undo/redo stack, bookmarks, and bilingual switching', () => {
    const store = useWorkspaceStore.getState();
    store.setLanguage('en');
    expect(useWorkspaceStore.getState().language).toBe('en');
    store.setLanguage('vi');
    expect(useWorkspaceStore.getState().language).toBe('vi');

    const tabId = 'test-tab-1';
    store.openDocumentTab({
      id: tabId,
      name: 'demo.pdf',
      bytes: new Uint8Array([37, 80, 68, 70]),
      byteVersion: 1,
      pageCount: 2,
      currentPage: 1,
      zoom: 1,
      isDirty: false,
      edits: createEmptyEdits([
        { uid: 'a', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 },
        { uid: 'b', sourcePageIndex: 2, rotationDelta: 0, widthPt: 595, heightPt: 842 },
      ]),
      undoStack: [],
      redoStack: [],
    });

    useWorkspaceStore.getState().addBookmark('Chương 1', 1);
    expect(useWorkspaceStore.getState().tabs[0].edits.bookmarks.length).toBe(1);
    expect(useWorkspaceStore.getState().tabs[0].isDirty).toBe(true);

    useWorkspaceStore.getState().undo();
    expect(useWorkspaceStore.getState().tabs[0].edits.bookmarks.length).toBe(0);

    useWorkspaceStore.getState().redo();
    expect(useWorkspaceStore.getState().tabs[0].edits.bookmarks.length).toBe(1);

    useWorkspaceStore.getState().toggleSplitView();
    expect(useWorkspaceStore.getState().splitView).toBe(true);

    useWorkspaceStore.getState().closeTab(tabId);
    expect(useWorkspaceStore.getState().tabs.length).toBe(0);
  });
});

describe('MinPDF WinRT OCR Routing & PKCS#7/PAdES Async Flow', () => {
  it('selects WinRT OCR only when required language pack is installed', () => {
    const enOnly = {
      available: true,
      languages: ['en-US'],
      hasVietnamese: false,
      hasEnglish: true,
    };
    const viAndEn = {
      available: true,
      languages: ['vi-VN', 'en-US'],
      hasVietnamese: true,
      hasEnglish: true,
    };
    const none = {
      available: false,
      languages: [],
      hasVietnamese: false,
      hasEnglish: false,
    };

    expect(canUseWinRtForLanguage(enOnly, 'eng')).toBe(true);
    expect(canUseWinRtForLanguage(enOnly, 'vie')).toBe(false);
    expect(canUseWinRtForLanguage(enOnly, 'vie+eng')).toBe(false);
    expect(canUseWinRtForLanguage(viAndEn, 'vie+eng')).toBe(true);
    expect(canUseWinRtForLanguage(viAndEn, 'vie')).toBe(true);
    expect(canUseWinRtForLanguage(none, 'eng')).toBe(false);
  });

  it('signs and verifies PAdES-B-B with Vietnamese UTF-8 CN and verificationStatus metadata', async () => {
    const sampleBytes = await generateInteractiveSamplePdf();
    const { p12Bytes, info } = await generateSelfSignedPkcs12Async({
      commonName: 'Nguyễn Minh Khôi',
      organization: 'MinPDF Studio',
      password: 'qa-password',
      algorithm: 'rsa2048',
    });
    const parsed = await parsePkcs12CertificateAsync(p12Bytes, 'qa-password');
    expect(parsed.subjectName).toBe('Nguyễn Minh Khôi (MinPDF Studio)');
    expect(parsed.sha256Fingerprint).toBe(info.sha256Fingerprint);

    const signed = await signPdfWithPkcs12(sampleBytes, {
      p12Bytes,
      p12Password: 'qa-password',
      subFilter: 'ETSI.CAdES.detached',
      reason: 'Automated QA',
      location: 'Hanoi',
      pageNumber: 1,
    });

    const verified = await verifyPdfDigitalSignaturesAsync(signed);
    expect(verified.length).toBe(1);
    expect(verified[0].signatureIntact).toBe(true);
    expect(verified[0].coversWholeDocument).toBe(true);
    expect(verified[0].verificationStatus).toBe('selfSignedValid');
    expect(verified[0].signerName).toBe('Nguyễn Minh Khôi (MinPDF Studio)');
    expect(verified[0].isPades).toBe(true);
  });
});
