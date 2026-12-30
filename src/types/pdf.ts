export type Language = 'vi' | 'en';

export type WorkspaceMode =
  | 'view'
  | 'annotate'
  | 'edit'
  | 'organize'
  | 'forms'
  | 'security';

export type ActiveTool =
  | 'select'
  | 'hand'
  | 'marqueeZoom'
  | 'highlight'
  | 'underline'
  | 'squiggly'
  | 'strikethrough'
  | 'ink'
  | 'highlighterInk'
  | 'eraser'
  | 'rect'
  | 'ellipse'
  | 'arrow'
  | 'line'
  | 'polygon'
  | 'note'
  | 'callout'
  | 'stamp'
  | 'measureDistance'
  | 'measurePerimeter'
  | 'measureArea'
  | 'addText'
  | 'editText'
  | 'addImage'
  | 'crop'
  | 'formText'
  | 'formCheckbox'
  | 'formDropdown'
  | 'formSignature'
  | 'placeSignature'
  | 'redactArea';

export type PaperTheme = 'original' | 'obsidian' | 'sepia' | 'slate';

export type ViewLayoutMode = 'continuous' | 'single' | 'spread';

export type LeftDockTab = 'thumbnails' | 'bookmarks' | 'annotations' | 'attachments';

export type RightDockTab = 'search' | 'properties' | 'ocr' | 'security';

export type MeasureUnit = 'mm' | 'cm' | 'm' | 'in' | 'pt';

export interface NormalizedRect {
  /** Normalized 0..1 relative to displayed page width/height (top-left origin) */
  x: number;
  y: number;
  width: number;
  height: number;
}

export interface NormalizedPoint {
  x: number;
  y: number;
  pressure?: number;
}

export interface AnnotationReply {
  id: string;
  author: string;
  content: string;
  createdAt: string;
}

export type AnnotationKind =
  | 'highlight'
  | 'underline'
  | 'squiggly'
  | 'strikethrough'
  | 'ink'
  | 'rect'
  | 'ellipse'
  | 'arrow'
  | 'line'
  | 'polygon'
  | 'note'
  | 'callout'
  | 'stamp'
  | 'measurement';

export interface PdfAnnotation {
  id: string;
  pageNumber: number; // 1-based current logical page index
  pageUid?: string; // immutable PageDescriptor.uid anchor
  kind: AnnotationKind;
  color: string;
  fillColor?: string;
  opacity: number;
  strokeWidth: number;
  dashed?: boolean;
  /** Used by text markups (multi-line quads) */
  rects?: NormalizedRect[];
  /** Bounding box for rect/ellipse/note/callout/stamp */
  rect?: NormalizedRect;
  /** Target pointer anchor for callout leader arrow */
  calloutAnchor?: NormalizedPoint;
  /** Path points for ink, line, arrow, polygon, measurements */
  points?: NormalizedPoint[];
  /** Note text, callout text, stamp label, or highlighted quoted text */
  text?: string;
  /** Stamp metadata */
  stampPreset?: string;
  stampImageDataUrl?: string;
  /** Measurement metadata */
  measureKind?: 'distance' | 'perimeter' | 'area';
  measureUnit?: MeasureUnit;
  measureValue?: number;
  author: string;
  createdAt: string;
  replies?: AnnotationReply[];
  /** True when imported from existing PDF native annotations */
  isNativeImported?: boolean;
  /** Original PDF indirect object number for updating/deleting native `/Annots` */
  nativeObjNum?: number;
}

export type BuiltinFontFamily = 'sans' | 'serif' | 'mono';
/** Built-in bundled font ('sans' | 'serif' | 'mono') or any installed/imported PC font family name */
export type FontFamilyChoice = BuiltinFontFamily | (string & {});

export type FontStyleSlot = 'regular' | 'bold' | 'italic' | 'boldItalic';

export interface SystemFontFamily {
  family: string;
  regularPath?: string;
  boldPath?: string;
  italicPath?: string;
  boldItalicPath?: string;
  defaultPath: string;
}

export interface CustomFontRecord {
  id: string;
  family: string;
  style: FontStyleSlot;
  fileName: string;
  sizeBytes: number;
  addedAt: number;
}

export type TextTransformChoice = 'none' | 'uppercase' | 'lowercase' | 'capitalize';

export interface TextEditItem {
  id: string;
  pageNumber: number;
  pageUid?: string;
  /** Whether this replaces existing text on the page or adds brand new text */
  isReplacement: boolean;
  originalText?: string;
  text: string;
  rect: NormalizedRect;
  fontFamily: FontFamilyChoice;
  fontSize: number; // In PDF points (6..144)
  bold: boolean;
  italic: boolean;
  underline?: boolean;
  strikethrough?: boolean;
  color: string;
  backgroundColor?: string; // 'transparent' or hex color (auto-sampled for replacement knockout)
  borderColor?: string;
  borderWidth?: number; // px / pt
  padding?: number; // px / pt
  opacity?: number; // 0.1..1
  rotation?: number; // -180..180 degrees
  align: 'left' | 'center' | 'right';
  lineHeight: number;
  letterSpacing?: number; // pt
  textTransform?: TextTransformChoice;
}

export interface InsertedImageItem {
  id: string;
  pageNumber: number;
  pageUid?: string;
  dataUrl: string;
  mimeType: 'image/png' | 'image/jpeg' | 'image/webp';
  rect: NormalizedRect;
  rotation: number; // degrees
  opacity: number;
  crop?: { top: number; right: number; bottom: number; left: number }; // 0..0.45
}

export type FormFieldType = 'text' | 'checkbox' | 'dropdown' | 'signature';

export interface CustomFormField {
  id: string;
  pageNumber: number;
  pageUid?: string;
  type: FormFieldType;
  name: string;
  rect: NormalizedRect;
  value: string | boolean;
  options?: string[];
  required?: boolean;
  multiline?: boolean;
  fontSize?: number;
}

export interface SavedSignature {
  id: string;
  label: string;
  mode: 'draw' | 'type' | 'image';
  dataUrl: string;
  showMetadataBadge?: boolean;
  createdAt: string;
}

export interface PlacedSignature {
  id: string;
  pageNumber: number;
  pageUid?: string;
  signatureId: string;
  dataUrl: string;
  rect: NormalizedRect;
  signerName: string;
  timestamp: string;
  showMetadataBadge: boolean;
}

export interface RedactionMark {
  id: string;
  pageNumber: number;
  pageUid?: string;
  rect: NormalizedRect;
  overlayText: string;
  fillColor: string;
  textColor: string;
  matchedText?: string;
  applied?: boolean;
}

export interface CustomBookmark {
  id: string;
  title: string;
  pageNumber: number;
  pageUid?: string;
  children: CustomBookmark[];
  isNative?: boolean;
}

export interface WatermarkConfig {
  enabled: boolean;
  mode: 'text' | 'image';
  text: string;
  imageDataUrl?: string;
  imageScale?: number; // 0.1..1.0 fraction of page width
  color: string;
  opacity: number;
  fontSize: number;
  rotation: number;
  tiled: boolean;
  layer: 'over' | 'under';
  pageRange: string; // e.g. "" for all, or "1-3, 5"
}

export interface HeaderFooterConfig {
  enabled: boolean;
  headerLeft: string;
  headerCenter: string;
  headerRight: string;
  footerLeft: string;
  footerCenter: string;
  footerRight: string;
  fontSize: number;
  color: string;
  marginPt: number;
  batesPrefix: string;
  batesStart: number;
  batesDigits: number;
}

export interface PageCropConfig {
  pageNumber: number;
  pageUid?: string;
  /** Fractions 0..0.45 trimmed from each edge */
  top: number;
  right: number;
  bottom: number;
  left: number;
}

export interface PageDescriptor {
  /** Unique client key for drag-reorder & stable object anchoring */
  uid: string;
  /** Original 1-based index in the loaded PDF bytes, or null if newly inserted blank page */
  sourcePageIndex: number | null;
  /** Optional external PDF source bytes (base64) when inserting pages from another PDF */
  externalPdfBase64?: string;
  /** 1-based page index inside externalPdfBase64 */
  externalSourcePageIndex?: number;
  /** Extra rotation delta applied by user: 0 | 90 | 180 | 270 */
  rotationDelta: number;
  /** Width & height in PDF points (default A4 595.28 x 841.89 for blank pages) */
  widthPt: number;
  heightPt: number;
  deleted?: boolean;
}

export interface OcrWordBox {
  text: string;
  bbox: NormalizedRect;
  confidence: number;
}

export interface OcrPageResult {
  pageNumber: number;
  pageUid?: string;
  text: string;
  words: OcrWordBox[];
  language: string;
  confidence: number;
  engineName?: string;
}

export interface AddedAttachmentItem {
  id: string;
  name: string;
  mimeType: string;
  bytesBase64: string;
  sizeBytes: number;
  description?: string;
}

export interface PdfMetadataInfo {
  title: string;
  author: string;
  subject: string;
  keywords: string;
  creator: string;
  producer: string;
  creationDate?: string;
  modificationDate?: string;
  isEncrypted?: boolean;
  fileSizeBytes?: number;
}

export interface PdfSecurityConfig {
  userPassword: string;
  ownerPassword: string;
  allowPrint: boolean;
  allowCopy: boolean;
  allowModify: boolean;
  allowAnnotate: boolean;
}

export type SignatureVerificationStatus =
  | 'trustedValid'
  | 'selfSignedValid'
  | 'unverifiedIssuer'
  | 'expired'
  | 'modifiedAfterSigning'
  | 'legacyUnverified'
  | 'invalid';

export interface DigitalSignatureVerification {
  id: string;
  fieldName: string;
  signerName: string;
  issuerName: string;
  serialNumber: string;
  reason?: string;
  location?: string;
  contactInfo?: string;
  signingTime?: string;
  validFrom?: string;
  validTo?: string;
  subFilter: string;
  isPades: boolean;
  byteRange: [number, number, number, number];
  coversWholeDocument: boolean;
  signatureIntact: boolean;
  certificateSelfSigned: boolean;
  sha256Fingerprint: string;
  verificationStatus?: SignatureVerificationStatus;
  verificationDetail?: string;
  algorithm?: string;
  chainVerified?: boolean;
  chainLength?: number;
  certificateExpired?: boolean;
  error?: string;
}

export interface SearchMatch {
  id: string;
  pageNumber: number;
  matchIndexInPage: number;
  text: string;
  snippet: string;
  rects: NormalizedRect[];
  source?: 'pdf' | 'ocr' | 'textEdit';
}

export interface DocumentEditsSnapshot {
  pages: PageDescriptor[];
  annotations: PdfAnnotation[];
  textEdits: TextEditItem[];
  images: InsertedImageItem[];
  formFields: CustomFormField[];
  nativeFormValues: Record<string, string | boolean>;
  signatures: PlacedSignature[];
  redactions: RedactionMark[];
  bookmarks: CustomBookmark[];
  crops: Record<number, PageCropConfig>;
  watermark: WatermarkConfig;
  headerFooter: HeaderFooterConfig;
  ocrLayers: Record<number, OcrPageResult>;
  addedAttachments: AddedAttachmentItem[];
  removedAttachmentNames: string[];
  deletedNativeAnnotIds?: number[];
  metadata: PdfMetadataInfo;
}

export interface OpenDocumentTab {
  id: string;
  name: string;
  filePath?: string;
  fileHandle?: FileSystemFileHandle;
  bytes: Uint8Array;
  byteVersion: number; // increments when underlying bytes change (save/compress/redact)
  pageCount: number;
  currentPage: number;
  zoom: number; // 0.25 to 6.0
  /** Temporary viewer-only rotation (0 | 90 | 180 | 270) that does NOT mutate the PDF file */
  viewRotation?: number;
  isDirty: boolean;
  /** Revision counters for exact isDirty tracking across undo/redo */
  savedRevision?: number;
  currentRevision?: number;
  lastSavedAt?: number;
  /** Last known file modification timestamp (ms) on disk to detect external edits before overwriting */
  diskLastModified?: number;
  password?: string;
  edits: DocumentEditsSnapshot;
  undoStack: Array<{ snapshot: DocumentEditsSnapshot; revision: number }>;
  redoStack: Array<{ snapshot: DocumentEditsSnapshot; revision: number }>;
}

export interface RecentFileEntry {
  id: string;
  name: string;
  filePath?: string;
  pageCount: number;
  sizeBytes: number;
  openedAt: number;
}
