import fs from 'node:fs';
import path from 'node:path';
import { describe, expect, it } from 'vitest';
import { PDFDocument, PDFName, degrees } from '@cantoo/pdf-lib';
import {
  getVisualPageTransform,
  normRectToRawPdf,
  serializeEditedPdf,
} from '@/services/pdf/pdfSerializer';
import {
  generateSelfSignedPkcs12,
  parsePkcs12Certificate,
  signPdfWithPkcs12,
  verifyPdfDigitalSignatures,
} from '@/services/pdf/digitalSignatureService';
import { generateInteractiveSamplePdf } from '@/services/pdf/samplePdfGenerator';
import { createEmptyEdits, useWorkspaceStore } from '@/stores/useWorkspaceStore';
import { createWebAdapter } from '@/services/platform/webAdapter';
import { searchInDocument } from '@/services/pdf/pdfRenderService';
import { openPdfSourceAsTab } from '@/services/pdf/documentActions';
import {
  parseFontMetadataFromBytes,
  registerCustomFontBytes,
  removeCustomFont,
  resolveCssFontFamily,
  resolveLocalFontBytesForPdf,
} from '@/services/fonts/fontRegistryService';
import type { PDFDocumentProxy } from 'pdfjs-dist/types/src/display/api';

// Minimal valid 1x1 transparent PNG data URL for image watermark / stamp / image tests
const TINY_PNG_DATA_URL =
  'data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+X2dIAAAAASUVORK5CYII=';

describe('Coordinate Transforms on Rotated & Cropped Pages', () => {
  it('computes accurate upright visual dimensions and CTM for 0/90/180/270 rotations with CropBox offset', async () => {
    const doc = await PDFDocument.create();
    const page = doc.addPage([600, 800]);
    // Set CropBox with non-zero offset: x=40, y=50, w=400, h=600
    page.setCropBox(40, 50, 400, 600);

    // 0 degrees: visual size = 400 x 600
    page.setRotation(degrees(0));
    const t0 = getVisualPageTransform(page);
    expect(t0.visW).toBeCloseTo(400, 4);
    expect(t0.visH).toBeCloseTo(600, 4);
    const raw0 = normRectToRawPdf({ x: 0, y: 0, width: 0.5, height: 0.25 }, page);
    // Top-left visual corner (vx=0..200, vy=450..600) -> raw x=40..240, y=500..650
    expect(raw0.x).toBeCloseTo(40, 4);
    expect(raw0.y).toBeCloseTo(500, 4);
    expect(raw0.width).toBeCloseTo(200, 4);
    expect(raw0.height).toBeCloseTo(150, 4);

    // 90 degrees clockwise: visual size swaps to 600 x 400
    page.setRotation(degrees(90));
    const t90 = getVisualPageTransform(page);
    expect(t90.visW).toBeCloseTo(600, 4);
    expect(t90.visH).toBeCloseTo(400, 4);
    // Full page rect [0,0,1,1] in visual space must map back to exact CropBox [40,50,400,600]
    const raw90Full = normRectToRawPdf({ x: 0, y: 0, width: 1, height: 1 }, page);
    expect(raw90Full.x).toBeCloseTo(40, 4);
    expect(raw90Full.y).toBeCloseTo(50, 4);
    expect(raw90Full.width).toBeCloseTo(400, 4);
    expect(raw90Full.height).toBeCloseTo(600, 4);

    // 180 degrees: visual size = 400 x 600; top-left visual maps to bottom-right raw
    page.setRotation(degrees(180));
    const t180 = getVisualPageTransform(page);
    expect(t180.visW).toBeCloseTo(400, 4);
    expect(t180.visH).toBeCloseTo(600, 4);
    const raw180 = normRectToRawPdf({ x: 0, y: 0, width: 0.25, height: 0.25 }, page);
    expect(raw180.x).toBeCloseTo(340, 4); // 40 + 400 - 100
    expect(raw180.y).toBeCloseTo(50, 4);
    expect(raw180.width).toBeCloseTo(100, 4);
    expect(raw180.height).toBeCloseTo(150, 4);

    // 270 degrees: visual size swaps to 600 x 400; full rect maps back to exact CropBox
    page.setRotation(degrees(270));
    const t270 = getVisualPageTransform(page);
    expect(t270.visW).toBeCloseTo(600, 4);
    expect(t270.visH).toBeCloseTo(400, 4);
    const raw270Full = normRectToRawPdf({ x: 0, y: 0, width: 1, height: 1 }, page);
    expect(raw270Full.x).toBeCloseTo(40, 4);
    expect(raw270Full.y).toBeCloseTo(50, 4);
    expect(raw270Full.width).toBeCloseTo(400, 4);
    expect(raw270Full.height).toBeCloseTo(600, 4);
  });

  it('serializes rotated+cropped pages with image watermark (under), callout arrow, image stamp, bookmarks, and attachments', async () => {
    const doc = await PDFDocument.create();
    const p1 = doc.addPage([595, 842]);
    p1.setCropBox(20, 30, 555, 782);
    p1.setRotation(degrees(90));
    const baseBytes = await doc.save();

    const edits = createEmptyEdits(
      [{ uid: 'rot1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 782, heightPt: 555 }],
      { title: 'Rotated Cropped Verification' }
    );

    edits.watermark = {
      enabled: true,
      mode: 'image',
      text: '',
      imageDataUrl: TINY_PNG_DATA_URL,
      imageScale: 0.35,
      fontSize: 40,
      color: '#22D3EE',
      opacity: 0.25,
      rotation: -30,
      tiled: false,
      layer: 'under',
      pageRange: '1',
    };

    edits.annotations.push(
      {
        id: 'callout1',
        pageNumber: 1,
        pageUid: 'rot1',
        kind: 'callout',
        color: '#22D3EE',
        opacity: 1,
        strokeWidth: 2,
        rect: { x: 0.5, y: 0.2, width: 0.3, height: 0.12 },
        calloutAnchor: { x: 0.25, y: 0.45 },
        text: 'Leader arrow callout',
        author: 'QA',
        createdAt: new Date().toISOString(),
      },
      {
        id: 'imgStamp1',
        pageNumber: 1,
        pageUid: 'rot1',
        kind: 'stamp',
        color: '#10B981',
        opacity: 0.9,
        strokeWidth: 2,
        rect: { x: 0.1, y: 0.1, width: 0.2, height: 0.1 },
        stampImageDataUrl: TINY_PNG_DATA_URL,
        author: 'QA',
        createdAt: new Date().toISOString(),
      },
      {
        id: 'ink1',
        pageNumber: 1,
        pageUid: 'rot1',
        kind: 'ink',
        color: '#F43F5E',
        opacity: 0.8,
        strokeWidth: 3,
        points: [
          { x: 0.1, y: 0.6 },
          { x: 0.2, y: 0.65 },
          { x: 0.35, y: 0.58 },
          { x: 0.5, y: 0.7 },
        ],
        author: 'QA',
        createdAt: new Date().toISOString(),
      }
    );

    edits.bookmarks.push({
      id: 'bm-root',
      title: 'Section 1',
      pageNumber: 1,
      pageUid: 'rot1',
      children: [
        { id: 'bm-child', title: 'Subsection 1.1', pageNumber: 1, pageUid: 'rot1', children: [] },
      ],
    });

    edits.addedAttachments.push({
      id: 'att1',
      name: 'notes.txt',
      mimeType: 'text/plain',
      bytesBase64: Buffer.from('Attached specification notes').toString('base64'),
      sizeBytes: 28,
    });

    const out = await serializeEditedPdf(baseBytes, edits);
    const reloaded = await PDFDocument.load(out);
    expect(reloaded.getPageCount()).toBe(1);
    expect(reloaded.getPage(0).getRotation().angle).toBe(90);
    // Outlines dictionary should be written to catalog
    expect(reloaded.catalog.has(PDFName.of('Outlines'))).toBe(true);
    // EmbeddedFiles Names tree should contain the new attachment
    expect(reloaded.catalog.has(PDFName.of('Names'))).toBe(true);
  });
});

describe('In-Place AcroForm Preservation & Password Roundtrip', () => {
  it('preserves native AcroForms in-place when page layout is unchanged', async () => {
    const sampleBytes = await generateInteractiveSamplePdf();
    const doc = await PDFDocument.load(sampleBytes);
    const pages = doc.getPages().map((p, idx) => ({
      uid: `sp_${idx + 1}`,
      sourcePageIndex: idx + 1,
      rotationDelta: 0,
      widthPt: p.getWidth(),
      heightPt: p.getHeight(),
    }));
    const edits = createEmptyEdits(pages);
    edits.nativeFormValues['department'] = 'MinPDF QA Team';

    const saved = await serializeEditedPdf(sampleBytes, edits);
    const reloaded = await PDFDocument.load(saved);
    const form = reloaded.getForm();
    const field = form.getTextField('department');
    expect(field.getText()).toBe('MinPDF QA Team');
  });

  it('supports encryptPdf -> password-authenticated save -> decryptPdf roundtrip', async () => {
    const sampleBytes = await generateInteractiveSamplePdf();
    const web = createWebAdapter();

    const encrypted = await web.encryptPdf(sampleBytes, {
      userPassword: 'open-password-123',
      ownerPassword: 'owner-password-456',
      allowPrint: true,
      allowCopy: false,
      allowModify: true,
      allowAnnotate: true,
    });

    // Verify encrypted PDF actually rejects empty password and opens with correct password
    await expect(PDFDocument.load(encrypted)).rejects.toThrow();
    const checkOpen = await PDFDocument.load(encrypted, { password: 'open-password-123' });
    expect(checkOpen.getPageCount()).toBe(3);

    const edits = createEmptyEdits([
      { uid: 'ep1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595.28, heightPt: 841.89 },
      { uid: 'ep2', sourcePageIndex: 2, rotationDelta: 0, widthPt: 595.28, heightPt: 841.89 },
      { uid: 'ep3', sourcePageIndex: 3, rotationDelta: 0, widthPt: 595.28, heightPt: 841.89 },
    ]);
    edits.bookmarks.push({
      id: 'b1',
      title: 'Locked Doc Bookmark',
      pageNumber: 2,
      pageUid: 'ep2',
      children: [],
    });

    const savedEncrypted = await serializeEditedPdf(encrypted, edits, {
      password: 'open-password-123',
    });

    // Re-saved encrypted PDF must remain password-protected until explicitly decrypted
    await expect(PDFDocument.load(savedEncrypted)).rejects.toThrow();

    const decrypted = await web.decryptPdf(savedEncrypted, 'open-password-123');
    const reloaded = await PDFDocument.load(decrypted);
    expect(reloaded.getPageCount()).toBe(3);
    expect(reloaded.catalog.has(PDFName.of('Outlines'))).toBe(true);
  });
});

describe('Cryptographic PKCS#7 & PAdES-B-B Digital Signatures', () => {
  it('signs PDF with PAdES-B-B (ETSI.CAdES.detached) and PKCS#7 (adbe.pkcs7.detached), verifies cryptographically, and detects 1-byte tampering', async () => {
    const sampleBytes = await generateInteractiveSamplePdf();
    const { p12Bytes, info } = generateSelfSignedPkcs12({
      commonName: 'MinPDF QA Signer',
      organization: 'MinPDF Security Lab',
      country: 'VN',
      email: 'qa@minpdf.local',
      validityDays: 365,
      password: 'cert-secret-pass',
    });

    const parsed = parsePkcs12Certificate(p12Bytes, 'cert-secret-pass');
    expect(parsed.subjectName).toContain('MinPDF QA Signer');
    expect(parsed.sha256Fingerprint).toBe(info.sha256Fingerprint);

    // 1. PAdES-B-B (ETSI.CAdES.detached) with visual seal
    const padesSigned = await signPdfWithPkcs12(sampleBytes, {
      p12Bytes,
      p12Password: 'cert-secret-pass',
      subFilter: 'ETSI.CAdES.detached',
      reason: 'Approved Technical Contract',
      location: 'Ho Chi Minh City',
      contactInfo: 'qa@minpdf.local',
      pageNumber: 1,
      visualRect: { x: 0.6, y: 0.8, width: 0.3, height: 0.1 },
    });

    const padesResults = verifyPdfDigitalSignatures(padesSigned);
    expect(padesResults.length).toBe(1);
    expect(padesResults[0].signatureIntact).toBe(true);
    expect(padesResults[0].coversWholeDocument).toBe(true);
    expect(padesResults[0].isPades).toBe(true);
    expect(padesResults[0].subFilter).toBe('ETSI.CAdES.detached');
    expect(padesResults[0].signerName).toContain('MinPDF QA Signer');
    expect(padesResults[0].reason).toBe('Approved Technical Contract');
    expect(padesResults[0].location).toBe('Ho Chi Minh City');
    expect(padesResults[0].error).toBeUndefined();

    // 2. Tamper detection: flip 1 byte inside ByteRange[0..b1] -> signature MUST fail verification
    const tampered = new Uint8Array(padesSigned);
    const targetOffset = Math.min(48, Math.max(10, padesResults[0].byteRange[1] - 20));
    tampered[targetOffset] ^= 0x01;
    const tamperedResults = verifyPdfDigitalSignatures(tampered);
    expect(tamperedResults.length).toBe(1);
    expect(tamperedResults[0].signatureIntact).toBe(false);
    expect(tamperedResults[0].error).toBeTruthy();

    // 3. Trailing bytes after signature -> coversWholeDocument must become false
    const appended = new Uint8Array(padesSigned.length + 12);
    appended.set(padesSigned, 0);
    appended.set(new TextEncoder().encode('\n%tamper-eof'), padesSigned.length);
    const appendedResults = verifyPdfDigitalSignatures(appended);
    expect(appendedResults.length).toBe(1);
    expect(appendedResults[0].coversWholeDocument).toBe(false);

    // 4. Classic PKCS#7 (adbe.pkcs7.detached)
    const pkcs7Signed = await signPdfWithPkcs12(sampleBytes, {
      p12Bytes,
      p12Password: 'cert-secret-pass',
      subFilter: 'adbe.pkcs7.detached',
      reason: 'PKCS7 Verification Test',
      location: 'Hanoi',
    });
    const pkcs7Results = verifyPdfDigitalSignatures(pkcs7Signed);
    expect(pkcs7Results.length).toBe(1);
    expect(pkcs7Results[0].signatureIntact).toBe(true);
    expect(pkcs7Results[0].isPades).toBe(false);
    expect(pkcs7Results[0].subFilter).toBe('adbe.pkcs7.detached');
  }, 20000);
});

describe('Store pageUid Remapping, Undo Checkpoints & Exact isDirty Tracking', () => {
  it('remaps all page-bound edits automatically across reorder, delete, and blank page insert', () => {
    const store = useWorkspaceStore.getState();
    const tabId = 'remap-tab';
    const pages = [
      { uid: 'uid-p1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 },
      { uid: 'uid-p2', sourcePageIndex: 2, rotationDelta: 0, widthPt: 595, heightPt: 842 },
      { uid: 'uid-p3', sourcePageIndex: 3, rotationDelta: 0, widthPt: 595, heightPt: 842 },
    ];
    const edits = createEmptyEdits(pages);
    edits.annotations.push(
      {
        id: 'a1',
        pageNumber: 1,
        kind: 'note',
        color: '#22D3EE',
        opacity: 1,
        strokeWidth: 2,
        rect: { x: 0.1, y: 0.1, width: 0.05, height: 0.05 },
        text: 'Note on P1',
        author: 'QA',
        createdAt: new Date().toISOString(),
      },
      {
        id: 'a3',
        pageNumber: 3,
        kind: 'note',
        color: '#F59E0B',
        opacity: 1,
        strokeWidth: 2,
        rect: { x: 0.2, y: 0.2, width: 0.05, height: 0.05 },
        text: 'Note on P3',
        author: 'QA',
        createdAt: new Date().toISOString(),
      }
    );
    edits.crops[3] = { pageNumber: 3, top: 0.05, right: 0.05, bottom: 0.05, left: 0.05 };
    edits.ocrLayers[2] = {
      pageNumber: 2,
      language: 'vie+eng',
      text: 'Scan page 2',
      words: [],
      confidence: 95,
    };
    edits.bookmarks.push({ id: 'bm3', title: 'Chapter 3', pageNumber: 3, children: [] });

    store.openDocumentTab({
      id: tabId,
      name: 'remap.pdf',
      bytes: new Uint8Array([37, 80, 68, 70]),
      byteVersion: 1,
      pageCount: 3,
      currentPage: 1,
      zoom: 1,
      isDirty: false,
      edits,
      undoStack: [],
      redoStack: [],
    });

    // Move P3 to index 0, delete P1, insert blank page at index 0 -> layout: [blank, P3, P2]
    useWorkspaceStore.getState().mutateActiveEdits((draft) => {
      draft.pages = [
        { uid: 'uid-blank', sourcePageIndex: null, rotationDelta: 0, widthPt: 595, heightPt: 842 },
        draft.pages[2], // uid-p3 -> becomes page 2
        draft.pages[1], // uid-p2 -> becomes page 3
      ];
    });

    const updated = useWorkspaceStore.getState().tabs.find((t) => t.id === tabId)!;
    // Annotation on deleted P1 must be removed; annotation on P3 must now be on page 2
    expect(updated.edits.annotations.map((a) => ({ id: a.id, page: a.pageNumber }))).toEqual([
      { id: 'a3', page: 2 },
    ]);
    // Crop from P3 must move to key 2
    expect(updated.edits.crops[2]?.pageNumber).toBe(2);
    expect(updated.edits.crops[3]).toBeUndefined();
    // OCR layer from P2 must move to key 3
    expect(updated.edits.ocrLayers[3]?.text).toBe('Scan page 2');
    expect(updated.edits.ocrLayers[2]).toBeUndefined();
    // Bookmark from P3 must move to page 2
    expect(updated.edits.bookmarks[0].pageNumber).toBe(2);

    useWorkspaceStore.getState().closeTab(tabId);
  });

  it('batches continuous drags via pushUndoCheckpoint and tracks exact isDirty across undo/redo/save', () => {
    const store = useWorkspaceStore.getState();
    const tabId = 'dirty-tab';
    store.openDocumentTab({
      id: tabId,
      name: 'dirty.pdf',
      bytes: new Uint8Array([37, 80, 68, 70]),
      byteVersion: 1,
      pageCount: 1,
      currentPage: 1,
      zoom: 1,
      isDirty: false,
      edits: createEmptyEdits([
        { uid: 'd1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 },
      ]),
      undoStack: [],
      redoStack: [],
    });

    expect(useWorkspaceStore.getState().tabs.find((t) => t.id === tabId)!.isDirty).toBe(false);

    // Simulate a drag gesture: 1 checkpoint + 5 live frames with recordHistory: false
    useWorkspaceStore.getState().pushUndoCheckpoint();
    for (let step = 1; step <= 5; step++) {
      useWorkspaceStore.getState().mutateActiveEdits(
        (draft) => {
          draft.metadata.title = `Frame ${step}`;
        },
        { recordHistory: false }
      );
    }

    let tab = useWorkspaceStore.getState().tabs.find((t) => t.id === tabId)!;
    expect(tab.undoStack.length).toBe(1);
    expect(tab.edits.metadata.title).toBe('Frame 5');
    expect(tab.isDirty).toBe(true);

    // Single Undo reverts entire drag gesture AND restores clean isDirty=false
    useWorkspaceStore.getState().undo();
    tab = useWorkspaceStore.getState().tabs.find((t) => t.id === tabId)!;
    expect(tab.edits.metadata.title).not.toBe('Frame 5');
    expect(tab.isDirty).toBe(false);

    // Redo restores Frame 5 and isDirty=true
    useWorkspaceStore.getState().redo();
    tab = useWorkspaceStore.getState().tabs.find((t) => t.id === tabId)!;
    expect(tab.edits.metadata.title).toBe('Frame 5');
    expect(tab.isDirty).toBe(true);

    // Mark saved -> isDirty=false; Undo past saved revision -> isDirty=true again
    useWorkspaceStore
      .getState()
      .replaceDocumentBytesAfterSave(tabId, new Uint8Array([37, 80, 68, 70]), { markClean: true });
    tab = useWorkspaceStore.getState().tabs.find((t) => t.id === tabId)!;
    expect(tab.isDirty).toBe(false);

    useWorkspaceStore.getState().undo();
    tab = useWorkspaceStore.getState().tabs.find((t) => t.id === tabId)!;
    expect(tab.isDirty).toBe(true);

    useWorkspaceStore.getState().closeTab(tabId);
  });
});

describe('Search Engine (Regex Error & OCR / TextEdit Coverage)', () => {
  it('returns regexError on invalid regex and searches across OCR layers and TextEdits', async () => {
    const fakePdf = {
      numPages: 1,
      getPage: async () => ({
        rotate: 0,
        getViewport: () => ({ width: 595, height: 842, transform: [1, 0, 0, -1, 0, 842] }),
        getTextContent: async () => ({ items: [{ str: 'Original PDF body text', transform: [12, 0, 0, 12, 40, 700], width: 120, height: 12 }] }),
      }),
    } as unknown as PDFDocumentProxy;

    const fakePages = [
      { uid: 's1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 },
    ];
    const badRegex = await searchInDocument(fakePdf, fakePages, '[unclosed-group', {
      caseSensitive: false,
      wholeWord: false,
      regex: true,
    });
    expect(badRegex.matches.length).toBe(0);
    expect(badRegex.regexError).toBeTruthy();

    const hits = await searchInDocument(fakePdf, fakePages, 'secret-token', {
      caseSensitive: false,
      wholeWord: false,
      regex: false,
      ocrLayers: {
        1: {
          pageNumber: 1,
          language: 'vie+eng',
          text: 'Scanned secret-token found',
          words: [],
          confidence: 96,
        },
      },
      textEdits: [
        {
          id: 'te1',
          pageNumber: 1,
          isReplacement: false,
          text: 'User added secret-token note',
          rect: { x: 0.1, y: 0.1, width: 0.3, height: 0.05 },
          fontFamily: 'sans',
          fontSize: 12,
          bold: false,
          italic: false,
          underline: false,
          strikethrough: false,
          color: '#000000',
          align: 'left',
          lineHeight: 1.2,
        },
      ],
    });

    expect(hits.regexError).toBeNull();
    expect(hits.matches.length).toBe(2);
    expect(hits.matches.map((m) => m.source).sort()).toEqual(['ocr', 'textEdit']);
  });
});

describe('Single-Instance Path Deduplication', () => {
  it('activates an existing tab when the same Windows filePath is opened again via Explorer', async () => {
    const store = useWorkspaceStore.getState();
    const tab1Id = 'explorer-tab-1';
    const tab2Id = 'explorer-tab-2';

    store.openDocumentTab({
      id: tab1Id,
      name: 'Contract.pdf',
      filePath: 'C:\\Users\\Demo\\Docs\\Contract.pdf',
      bytes: new Uint8Array([37, 80, 68, 70]),
      byteVersion: 1,
      pageCount: 1,
      currentPage: 1,
      zoom: 1,
      isDirty: false,
      edits: createEmptyEdits([
        { uid: 'e1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 },
      ]),
      undoStack: [],
      redoStack: [],
    });
    store.openDocumentTab({
      id: tab2Id,
      name: 'Invoice.pdf',
      filePath: 'C:\\Users\\Demo\\Docs\\Invoice.pdf',
      bytes: new Uint8Array([37, 80, 68, 70]),
      byteVersion: 1,
      pageCount: 1,
      currentPage: 1,
      zoom: 1,
      isDirty: false,
      edits: createEmptyEdits([
        { uid: 'e2', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 },
      ]),
      undoStack: [],
      redoStack: [],
    });

    // Currently tab2 is active; re-opening Contract.pdf with extended Windows prefix & different case
    // should focus tab1 without adding a 3rd duplicate tab
    expect(useWorkspaceStore.getState().activeTabId).toBe(tab2Id);
    const res = await openPdfSourceAsTab({
      name: 'Contract.pdf',
      filePath: '\\\\?\\c:/users/demo/docs/contract.pdf',
      bytes: new Uint8Array([37, 80, 68, 70]),
      lastModified: Date.now(),
    });

    expect(res.ok).toBe(true);
    if (res.ok) expect(res.tabId).toBe(tab1Id);
    expect(useWorkspaceStore.getState().activeTabId).toBe(tab1Id);
    expect(useWorkspaceStore.getState().tabs.length).toBe(2);

    useWorkspaceStore.getState().closeTab(tab1Id);
    useWorkspaceStore.getState().closeTab(tab2Id);
  });
});

describe('Local & System Font Registry and PDF Unicode Embedding', () => {
  it('parses TTF SFNT name table, registers imported font, and embeds subsetted Unicode font into saved PDF', async () => {
    const ttfPath = path.resolve(process.cwd(), 'public/fonts/serif-regular.ttf');
    const ttfBytes = new Uint8Array(fs.readFileSync(ttfPath));

    const parsed = parseFontMetadataFromBytes(ttfBytes, 'serif-regular.ttf');
    expect(parsed.family.length).toBeGreaterThan(0);
    expect(parsed.style).toBe('regular');

    const record = await registerCustomFontBytes('serif-regular.ttf', ttfBytes);
    try {
      expect(resolveCssFontFamily(record.family)).toContain(`"${record.family}"`);
      const resolved = await resolveLocalFontBytesForPdf(record.family, false, false);
      expect(resolved).not.toBeNull();
      expect(resolved!.byteLength).toBe(ttfBytes.byteLength);

      const doc = await PDFDocument.create();
      doc.addPage([595, 842]);
      const baseBytes = await doc.save();

      const edits = createEmptyEdits([
        { uid: 'fp1', sourcePageIndex: 1, rotationDelta: 0, widthPt: 595, heightPt: 842 },
      ]);
      edits.textEdits.push({
        id: 'te-custom-font',
        pageNumber: 1,
        pageUid: 'fp1',
        isReplacement: false,
        text: 'Hợp đồng tiếng Việt dùng font từ máy tính — Đã xác nhận!',
        rect: { x: 0.1, y: 0.2, width: 0.7, height: 0.08 },
        fontFamily: record.family,
        fontSize: 16,
        bold: false,
        italic: false,
        underline: false,
        strikethrough: false,
        color: '#0F172A',
        align: 'left',
        lineHeight: 1.3,
      });

      const outBytes = await serializeEditedPdf(baseBytes, edits);
      const reloaded = await PDFDocument.load(outBytes);
      expect(reloaded.getPageCount()).toBe(1);
      // Embedded subsetted Unicode TTF font makes the PDF substantially larger than a Helvetica-only PDF
      expect(outBytes.byteLength).toBeGreaterThan(5000);
    } finally {
      await removeCustomFont(record.id);
    }
  });
});
