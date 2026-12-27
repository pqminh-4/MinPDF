import type {
  BuiltinFontFamily,
  CustomFontRecord,
  FontFamilyChoice,
  FontStyleSlot,
  SystemFontFamily,
} from '@/types/pdf';
import { getPlatformBridge } from '@/services/platform/platformBridge';

const IDB_NAME = 'minpdf_local_fonts_v1';
const IDB_STORE = 'custom_fonts';

interface StoredCustomFont extends CustomFontRecord {
  bytes: ArrayBuffer;
}

interface BrowserLocalFontHandle {
  family: string;
  fullName: string;
  postscriptName: string;
  style: string;
  blob: () => Promise<Blob>;
}

const BUILTIN_CSS_MAP: Record<BuiltinFontFamily, string> = {
  sans: '"Be Vietnam Pro", "Segoe UI", sans-serif',
  serif: '"Noto Serif", Georgia, serif',
  mono: '"JetBrains Mono", Consolas, monospace',
};

export function isBuiltinFontFamily(family: FontFamilyChoice): family is BuiltinFontFamily {
  return family === 'sans' || family === 'serif' || family === 'mono';
}

export function resolveCssFontFamily(family: FontFamilyChoice): string {
  if (isBuiltinFontFamily(family)) {
    return BUILTIN_CSS_MAP[family];
  }
  const safeName = family.replace(/["\\]/g, '').trim();
  if (!safeName) return BUILTIN_CSS_MAP.sans;
  return `"${safeName}", "Be Vietnam Pro", sans-serif`;
}

export function getDisplayFontLabel(family: FontFamilyChoice): string {
  if (family === 'sans') return 'Sans (Be Vietnam Pro)';
  if (family === 'serif') return 'Serif (Noto Serif)';
  if (family === 'mono') return 'Mono (JetBrains Mono)';
  return family;
}

/** Lightweight pure-JS OpenType / TrueType `name` table parser for user-imported `.ttf`/`.otf` files */
export function parseFontMetadataFromBytes(
  bytes: Uint8Array,
  fallbackFileName: string
): { family: string; style: FontStyleSlot } {
  const fallbackName = fallbackFileName
    .replace(/\.(ttf|otf)$/i, '')
    .replace(/[_-]+/g, ' ')
    .trim() || 'Custom Font';

  if (bytes.byteLength < 12) {
    return { family: fallbackName, style: classifyStyleName(fallbackName) };
  }

  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  const tag0 = view.getUint32(0, false);
  // 0x00010000 (TTF), 0x4F54544F ('OTTO'), 0x74727565 ('true')
  if (tag0 !== 0x00010000 && tag0 !== 0x4f54544f && tag0 !== 0x74727565) {
    return { family: fallbackName, style: classifyStyleName(fallbackName) };
  }

  const numTables = view.getUint16(4, false);
  let nameOffset = 0;
  let nameLength = 0;

  for (let i = 0; i < numTables; i++) {
    const recOff = 12 + i * 16;
    if (recOff + 16 > bytes.byteLength) break;
    const t0 = bytes[recOff];
    const t1 = bytes[recOff + 1];
    const t2 = bytes[recOff + 2];
    const t3 = bytes[recOff + 3];
    if (t0 === 0x6e && t1 === 0x61 && t2 === 0x6d && t3 === 0x65) {
      // 'name'
      nameOffset = view.getUint32(recOff + 8, false);
      nameLength = view.getUint32(recOff + 12, false);
      break;
    }
  }

  if (!nameOffset || nameOffset + 6 > bytes.byteLength || nameOffset + nameLength > bytes.byteLength) {
    return { family: fallbackName, style: classifyStyleName(fallbackName) };
  }

  const count = view.getUint16(nameOffset + 2, false);
  const stringOffset = nameOffset + view.getUint16(nameOffset + 4, false);

  let fam1: { prio: number; text: string } | null = null;
  let fam16: { prio: number; text: string } | null = null;
  let sub2: { prio: number; text: string } | null = null;
  let sub17: { prio: number; text: string } | null = null;

  for (let i = 0; i < count; i++) {
    const rec = nameOffset + 6 + i * 12;
    if (rec + 12 > bytes.byteLength) break;
    const platformId = view.getUint16(rec, false);
    const encodingId = view.getUint16(rec + 2, false);
    const languageId = view.getUint16(rec + 4, false);
    const nameId = view.getUint16(rec + 6, false);
    const length = view.getUint16(rec + 8, false);
    const offset = view.getUint16(rec + 10, false);

    if (nameId !== 1 && nameId !== 2 && nameId !== 16 && nameId !== 17) continue;

    let prio = 0;
    if (platformId === 3 && (encodingId === 1 || encodingId === 10)) {
      prio = languageId === 0x0409 ? 5 : 4;
    } else if (platformId === 0) {
      prio = 3;
    } else if (platformId === 1 && encodingId === 0) {
      prio = languageId === 0 ? 2 : 1;
    }
    if (prio === 0) continue;

    const start = stringOffset + offset;
    const end = start + length;
    if (end > bytes.byteLength || length === 0) continue;

    let text = '';
    if (platformId === 0 || platformId === 3) {
      for (let j = start; j + 1 < end; j += 2) {
        const code = (bytes[j] << 8) | bytes[j + 1];
        if (code !== 0) text += String.fromCharCode(code);
      }
    } else {
      for (let j = start; j < end; j++) {
        if (bytes[j] !== 0) text += String.fromCharCode(bytes[j]);
      }
    }
    text = text.trim();
    if (!text) continue;

    if (nameId === 1 && (!fam1 || prio > fam1.prio)) fam1 = { prio, text };
    if (nameId === 16 && (!fam16 || prio > fam16.prio)) fam16 = { prio, text };
    if (nameId === 2 && (!sub2 || prio > sub2.prio)) sub2 = { prio, text };
    if (nameId === 17 && (!sub17 || prio > sub17.prio)) sub17 = { prio, text };
  }

  const family = fam16?.text || fam1?.text || fallbackName;
  const subfamily = sub17?.text || sub2?.text || 'Regular';
  return { family, style: classifyStyleName(subfamily) };
}

function classifyStyleName(subfamily: string): FontStyleSlot {
  const low = subfamily.toLowerCase();
  const isItalic = low.includes('italic') || low.includes('oblique');
  const isBold =
    low.includes('bold') || low.includes('heavy') || low.includes('black');
  if (isBold && isItalic) return 'boldItalic';
  if (isBold) return 'bold';
  if (isItalic) return 'italic';
  return 'regular';
}

function openFontDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === 'undefined') return Promise.resolve(null);
  return new Promise((resolve) => {
    try {
      const req = indexedDB.open(IDB_NAME, 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(IDB_STORE)) {
          db.createObjectStore(IDB_STORE, { keyPath: 'id' });
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

// ============================================================================
// In-memory state & reactive listeners
// ============================================================================

let initialized = false;
let initPromise: Promise<void> | null = null;
let systemFonts: SystemFontFamily[] = [];
let systemFontsLoaded = false;

const customFontsById = new Map<string, { meta: CustomFontRecord; bytes: Uint8Array }>();
const systemFontBytesCache = new Map<string, Uint8Array>();
const browserLocalFontHandles = new Map<string, BrowserLocalFontHandle[]>();
const registeredBrowserFaces = new Set<string>();
const listeners = new Set<() => void>();

function notifyListeners() {
  for (const fn of listeners) {
    try {
      fn();
    } catch {
      // ignore subscriber errors
    }
  }
}

export function subscribeFontRegistry(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

async function registerFontFaceInBrowser(
  family: string,
  bytes: Uint8Array,
  style: FontStyleSlot
): Promise<void> {
  if (typeof FontFace === 'undefined' || typeof document === 'undefined' || !document.fonts) {
    return;
  }
  const key = `${family.toLowerCase()}::${style}`;
  if (registeredBrowserFaces.has(key)) return;
  registeredBrowserFaces.add(key);

  const descriptors: FontFaceDescriptors = {
    weight: style === 'bold' || style === 'boldItalic' ? '700' : '400',
    style: style === 'italic' || style === 'boldItalic' ? 'italic' : 'normal',
  };

  try {
    const safeCopy = new Uint8Array(bytes.byteLength);
    safeCopy.set(bytes);
    const face = new FontFace(family, safeCopy.buffer, descriptors);
    const loaded = await face.load();
    document.fonts.add(loaded);
  } catch {
    // Allow OS fallback rendering if FontFace decoding fails for an exotic font
    registeredBrowserFaces.delete(key);
  }
}

/** Loads persisted custom imported fonts from IndexedDB & triggers Desktop system font scan */
export async function initFontRegistry(): Promise<void> {
  if (initialized) return;
  if (initPromise) return initPromise;

  initPromise = (async () => {
    // 1. Load custom imported fonts from IndexedDB
    const db = await openFontDb();
    if (db) {
      await new Promise<void>((resolve) => {
        try {
          const tx = db.transaction(IDB_STORE, 'readonly');
          const store = tx.objectStore(IDB_STORE);
          const req = store.getAll();
          req.onsuccess = async () => {
            const rows = (req.result || []) as StoredCustomFont[];
            for (const row of rows) {
              const bytes = new Uint8Array(row.bytes);
              const meta: CustomFontRecord = {
                id: row.id,
                family: row.family,
                style: row.style,
                fileName: row.fileName,
                sizeBytes: row.sizeBytes || bytes.byteLength,
                addedAt: row.addedAt || Date.now(),
              };
              customFontsById.set(meta.id, { meta, bytes });
              void registerFontFaceInBrowser(meta.family, bytes, meta.style);
            }
            resolve();
          };
          req.onerror = () => resolve();
        } catch {
          resolve();
        }
      });
    }

    // 2. Scan installed OS fonts on Desktop automatically
    const bridge = getPlatformBridge();
    if (bridge.isDesktop && !systemFontsLoaded) {
      systemFonts = await bridge.listSystemFonts();
      systemFontsLoaded = true;
    }

    initialized = true;
    notifyListeners();
  })();

  return initPromise;
}

export async function refreshSystemFonts(): Promise<SystemFontFamily[]> {
  const bridge = getPlatformBridge();
  if (bridge.isDesktop) {
    systemFonts = await bridge.listSystemFonts();
    systemFontsLoaded = true;
    notifyListeners();
    return systemFonts;
  }
  return scanBrowserLocalFonts();
}

/** On Web (Chrome/Edge), uses the browser Local Font Access API on user click to discover PC fonts */
export async function scanBrowserLocalFonts(): Promise<SystemFontFamily[]> {
  const win = typeof window !== 'undefined' ? (window as unknown as {
    queryLocalFonts?: () => Promise<BrowserLocalFontHandle[]>;
  }) : null;
  if (!win || typeof win.queryLocalFonts !== 'function') {
    return systemFonts;
  }
  try {
    const handles = await win.queryLocalFonts();
    browserLocalFontHandles.clear();
    const byFamily = new Map<string, { displayName: string; handles: BrowserLocalFontHandle[] }>();
    for (const h of handles) {
      if (!h.family) continue;
      const key = h.family.toLowerCase();
      const entry = byFamily.get(key) || { displayName: h.family, handles: [] };
      entry.handles.push(h);
      byFamily.set(key, entry);
    }
    const families: SystemFontFamily[] = [];
    for (const [key, entry] of byFamily.entries()) {
      browserLocalFontHandles.set(key, entry.handles);
      families.push({
        family: entry.displayName,
        defaultPath: `local-font://${entry.displayName}`,
      });
    }
    families.sort((a, b) => a.family.localeCompare(b.family));
    systemFonts = families;
    systemFontsLoaded = true;
    notifyListeners();
    return systemFonts;
  } catch {
    return systemFonts;
  }
}

export function supportsBrowserLocalFonts(): boolean {
  return (
    typeof window !== 'undefined' &&
    typeof (window as unknown as { queryLocalFonts?: unknown }).queryLocalFonts === 'function'
  );
}

export function getSystemFontFamilies(): SystemFontFamily[] {
  return systemFonts;
}

export function getCustomFontRecords(): CustomFontRecord[] {
  return Array.from(customFontsById.values())
    .map((v) => v.meta)
    .sort((a, b) => a.family.localeCompare(b.family));
}

export function getUniqueCustomFontFamilyNames(): string[] {
  const seen = new Map<string, string>();
  for (const { meta } of customFontsById.values()) {
    const key = meta.family.toLowerCase();
    if (!seen.has(key)) seen.set(key, meta.family);
  }
  return Array.from(seen.values()).sort((a, b) => a.localeCompare(b));
}

/** Imports `.ttf`/`.otf` bytes into the app registry (and persists them to IndexedDB) */
export async function registerCustomFontBytes(
  fileName: string,
  bytes: Uint8Array
): Promise<CustomFontRecord> {
  const { family, style } = parseFontMetadataFromBytes(bytes, fileName);
  const id = `cfont_${family.toLowerCase().replace(/[^a-z0-9]+/g, '_')}_${style}_${Date.now().toString(36)}`;
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);

  const meta: CustomFontRecord = {
    id,
    family,
    style,
    fileName,
    sizeBytes: copy.byteLength,
    addedAt: Date.now(),
  };

  customFontsById.set(id, { meta, bytes: copy });
  await registerFontFaceInBrowser(family, copy, style);

  const db = await openFontDb();
  if (db) {
    await new Promise<void>((resolve) => {
      try {
        const tx = db.transaction(IDB_STORE, 'readwrite');
        const store = tx.objectStore(IDB_STORE);
        const stored: StoredCustomFont = { ...meta, bytes: copy.buffer };
        store.put(stored);
        tx.oncomplete = () => resolve();
        tx.onerror = () => resolve();
      } catch {
        resolve();
      }
    });
  }

  notifyListeners();
  return meta;
}

/** Opens the OS file picker to import one or more `.ttf` / `.otf` fonts into MinPDF */
export async function importCustomFontsFromDisk(): Promise<CustomFontRecord[]> {
  const picked = await getPlatformBridge().pickLocalFontFiles();
  const imported: CustomFontRecord[] = [];
  for (const file of picked) {
    const rec = await registerCustomFontBytes(file.name, file.bytes);
    imported.push(rec);
  }
  return imported;
}

export async function removeCustomFont(id: string): Promise<void> {
  customFontsById.delete(id);
  const db = await openFontDb();
  if (db) {
    await new Promise<void>((resolve) => {
      try {
        const tx = db.transaction(IDB_STORE, 'readwrite');
        tx.objectStore(IDB_STORE).delete(id);
        tx.oncomplete = () => resolve();
        tx.onerror = () => resolve();
      } catch {
        resolve();
      }
    });
  }
  notifyListeners();
}

export function removeCustomFontFamilyInMemory(family: string): void {
  const low = family.toLowerCase();
  for (const [id, entry] of customFontsById.entries()) {
    if (entry.meta.family.toLowerCase() === low) {
      customFontsById.delete(id);
    }
  }
  notifyListeners();
}

function pickBestVariant<T>(
  variants: Partial<Record<FontStyleSlot, T>>,
  bold?: boolean,
  italic?: boolean
): T | undefined {
  if (bold && italic) {
    return variants.boldItalic ?? variants.bold ?? variants.italic ?? variants.regular;
  }
  if (bold) {
    return variants.bold ?? variants.boldItalic ?? variants.regular ?? variants.italic;
  }
  if (italic) {
    return variants.italic ?? variants.boldItalic ?? variants.regular ?? variants.bold;
  }
  return variants.regular ?? variants.bold ?? variants.italic ?? variants.boldItalic;
}

async function readDesktopFontCached(path: string): Promise<Uint8Array | null> {
  const cached = systemFontBytesCache.get(path);
  if (cached) return cached;
  try {
    const bytes = await getPlatformBridge().readSystemFontBytes(path);
    systemFontBytesCache.set(path, bytes);
    return bytes;
  } catch {
    return null;
  }
}

/** Ensures a selected system or custom font is loaded into `document.fonts` for crisp WYSIWYG editing */
export async function ensureFontLoadedForDisplay(family: FontFamilyChoice): Promise<void> {
  if (isBuiltinFontFamily(family)) return;
  await initFontRegistry();

  const low = family.toLowerCase();

  // 1. Custom imported fonts
  let matchedCustom = false;
  for (const { meta, bytes } of customFontsById.values()) {
    if (meta.family.toLowerCase() === low) {
      matchedCustom = true;
      await registerFontFaceInBrowser(meta.family, bytes, meta.style);
    }
  }
  if (matchedCustom) return;

  // 2. Desktop OS system fonts
  const sys = systemFonts.find((f) => f.family.toLowerCase() === low);
  if (!sys) return;

  const bridge = getPlatformBridge();
  if (bridge.isDesktop) {
    const pairs: Array<[FontStyleSlot, string | undefined]> = [
      ['regular', sys.regularPath || sys.defaultPath],
      ['bold', sys.boldPath],
      ['italic', sys.italicPath],
      ['boldItalic', sys.boldItalicPath],
    ];
    for (const [slot, path] of pairs) {
      if (!path) continue;
      const bytes = await readDesktopFontCached(path);
      if (bytes) {
        await registerFontFaceInBrowser(sys.family, bytes, slot);
      }
    }
  }
}

/**
 * Resolves raw `.ttf`/`.otf` bytes for embedding into a saved PDF via `pdfDoc.embedFont(bytes, { subset: true })`.
 * Returns `null` for built-in `'sans' | 'serif' | 'mono'` (which use MinPDF's bundled Unicode FontBundle).
 */
export async function resolveLocalFontBytesForPdf(
  family: FontFamilyChoice,
  bold?: boolean,
  italic?: boolean
): Promise<Uint8Array | null> {
  if (isBuiltinFontFamily(family)) return null;
  await initFontRegistry();

  const low = family.toLowerCase();

  // 1. Priority: user-imported custom fonts
  const customVariants: Partial<Record<FontStyleSlot, Uint8Array>> = {};
  let hasCustom = false;
  for (const { meta, bytes } of customFontsById.values()) {
    if (meta.family.toLowerCase() === low) {
      customVariants[meta.style] = bytes;
      hasCustom = true;
    }
  }
  if (hasCustom) {
    return pickBestVariant(customVariants, bold, italic) || null;
  }

  // 2. Desktop OS installed fonts
  const sys = systemFonts.find((f) => f.family.toLowerCase() === low);
  if (sys && getPlatformBridge().isDesktop) {
    const chosenPath =
      pickBestVariant(
        {
          regular: sys.regularPath,
          bold: sys.boldPath,
          italic: sys.italicPath,
          boldItalic: sys.boldItalicPath,
        },
        bold,
        italic
      ) || sys.defaultPath;

    if (chosenPath) {
      return await readDesktopFontCached(chosenPath);
    }
  }

  // 3. Web Local Font Access API handles (Chrome / Edge)
  const webHandles = browserLocalFontHandles.get(low);
  if (webHandles && webHandles.length > 0) {
    const variants: Partial<Record<FontStyleSlot, BrowserLocalFontHandle>> = {};
    for (const h of webHandles) {
      const slot = classifyStyleName(h.style || '');
      if (!variants[slot]) variants[slot] = h;
    }
    const chosen = pickBestVariant(variants, bold, italic) || webHandles[0];
    try {
      const blob = await chosen.blob();
      const buf = await blob.arrayBuffer();
      return new Uint8Array(buf);
    } catch {
      return null;
    }
  }

  return null;
}
