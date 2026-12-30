import type { DocumentEditsSnapshot, OpenDocumentTab } from '@/types/pdf';

const DB_NAME = 'minpdf_autosave_v1';
const STORE_NAME = 'drafts';
const SESSION_STORAGE_KEY = 'minpdf_session_restore_v1';

export interface SavedSessionTabEntry {
  filePath: string;
  name: string;
  currentPage: number;
  zoom: number;
}

export interface SavedSessionState {
  tabs: SavedSessionTabEntry[];
  activeFilePath?: string;
  savedAt: number;
}

export interface AutosaveDraftRecord {
  key: string;
  name: string;
  filePath?: string;
  savedAt: number;
  edits: DocumentEditsSnapshot;
}

export function buildDraftKey(tab: Pick<OpenDocumentTab, 'name' | 'filePath' | 'pageCount'>): string {
  if (tab.filePath) {
    return `path:${tab.filePath.replace(/^\\\\\?\\/, '').replace(/\\/g, '/').toLowerCase()}`;
  }
  return `name:${tab.name.toLowerCase()}:${tab.pageCount}`;
}

function openAutosaveDb(): Promise<IDBDatabase | null> {
  if (typeof indexedDB === 'undefined') return Promise.resolve(null);
  return new Promise((resolve) => {
    try {
      const req = indexedDB.open(DB_NAME, 1);
      req.onupgradeneeded = () => {
        const db = req.result;
        if (!db.objectStoreNames.contains(STORE_NAME)) {
          db.createObjectStore(STORE_NAME, { keyPath: 'key' });
        }
      };
      req.onsuccess = () => resolve(req.result);
      req.onerror = () => resolve(null);
    } catch {
      resolve(null);
    }
  });
}

export async function saveAutosaveDraft(
  tab: OpenDocumentTab,
  edits: DocumentEditsSnapshot
): Promise<void> {
  const db = await openAutosaveDb();
  if (!db) return;
  const record: AutosaveDraftRecord = {
    key: buildDraftKey(tab),
    name: tab.name,
    filePath: tab.filePath,
    savedAt: Date.now(),
    edits,
  };
  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, 'readwrite');
      tx.objectStore(STORE_NAME).put(record);
      tx.oncomplete = () => {
        db.close();
        resolve();
      };
      tx.onerror = () => {
        db.close();
        resolve();
      };
    } catch {
      db.close();
      resolve();
    }
  });
}

export async function loadAutosaveDraft(
  tab: Pick<OpenDocumentTab, 'name' | 'filePath' | 'pageCount'>
): Promise<AutosaveDraftRecord | null> {
  const db = await openAutosaveDb();
  if (!db) return null;
  const key = buildDraftKey(tab);
  return new Promise((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, 'readonly');
      const req = tx.objectStore(STORE_NAME).get(key);
      req.onsuccess = () => {
        db.close();
        resolve((req.result as AutosaveDraftRecord | undefined) ?? null);
      };
      req.onerror = () => {
        db.close();
        resolve(null);
      };
    } catch {
      db.close();
      resolve(null);
    }
  });
}

export async function clearAutosaveDraft(
  tab: Pick<OpenDocumentTab, 'name' | 'filePath' | 'pageCount'>
): Promise<void> {
  const db = await openAutosaveDb();
  if (!db) return;
  const key = buildDraftKey(tab);
  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, 'readwrite');
      tx.objectStore(STORE_NAME).delete(key);
      tx.oncomplete = () => {
        db.close();
        resolve();
      };
      tx.onerror = () => {
        db.close();
        resolve();
      };
    } catch {
      db.close();
      resolve();
    }
  });
}

export function saveSessionState(tabs: OpenDocumentTab[], activeTabId: string | null): void {
  try {
    const entries: SavedSessionTabEntry[] = tabs
      .filter((t) => Boolean(t.filePath))
      .slice(0, 12)
      .map((t) => ({
        filePath: t.filePath!,
        name: t.name,
        currentPage: t.currentPage,
        zoom: t.zoom,
      }));
    const active = tabs.find((t) => t.id === activeTabId);
    const payload: SavedSessionState = {
      tabs: entries,
      activeFilePath: active?.filePath,
      savedAt: Date.now(),
    };
    localStorage.setItem(SESSION_STORAGE_KEY, JSON.stringify(payload));
  } catch {
    // ignore storage quota
  }
}

export function loadSavedSessionState(): SavedSessionState | null {
  try {
    const raw = localStorage.getItem(SESSION_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw) as SavedSessionState;
    if (!Array.isArray(parsed.tabs)) return null;
    return parsed;
  } catch {
    return null;
  }
}

export async function clearAllAutosaveDrafts(): Promise<void> {
  const db = await openAutosaveDb();
  if (!db) return;
  await new Promise<void>((resolve) => {
    try {
      const tx = db.transaction(STORE_NAME, 'readwrite');
      tx.objectStore(STORE_NAME).clear();
      tx.oncomplete = () => {
        db.close();
        resolve();
      };
      tx.onerror = () => {
        db.close();
        resolve();
      };
    } catch {
      db.close();
      resolve();
    }
  });
}

export function clearSavedSessionState(): void {
  try {
    localStorage.removeItem(SESSION_STORAGE_KEY);
  } catch {
    // ignore
  }
}
