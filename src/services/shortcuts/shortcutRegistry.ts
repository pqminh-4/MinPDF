import type { ActiveTool, Language, WorkspaceMode } from '@/types/pdf';

export type ShortcutCategory =
  | 'file'
  | 'navigation'
  | 'modes'
  | 'tools'
  | 'editing'
  | 'studios';

export interface ShortcutDefinition {
  id: string;
  category: ShortcutCategory;
  /** Human-readable keycaps rendered in UI (e.g. ['Ctrl', 'Shift', 'S']) */
  keys: string[];
  /** Compact inline badge string for tooltips & Command Palette (e.g. 'Ctrl+Shift+S') */
  badge: string;
  labelVi: string;
  labelEn: string;
  requiresDocument?: boolean;
}

export const SHORTCUT_CATEGORIES: Array<{
  id: ShortcutCategory;
  labelVi: string;
  labelEn: string;
}> = [
  { id: 'file', labelVi: 'Tệp tin & Tab', labelEn: 'Files & Tabs' },
  { id: 'navigation', labelVi: 'Xem, Thu phóng & Điều hướng', labelEn: 'View, Zoom & Navigation' },
  { id: 'modes', labelVi: 'Chuyển Chế Độ Làm Việc', labelEn: 'Workspace Modes' },
  { id: 'tools', labelVi: 'Công Cụ Tác Vụ Một Phím', labelEn: 'Single-Key Studio Tools' },
  { id: 'editing', labelVi: 'Chỉnh Sửa & Lịch Sử', labelEn: 'Editing & History' },
  { id: 'studios', labelVi: 'Mở Nhanh Công Cụ Chuyên Sâu', labelEn: 'Studio Modals & Panels' },
];

export const KEYBOARD_SHORTCUTS: ShortcutDefinition[] = [
  // File & Tabs
  {
    id: 'open',
    category: 'file',
    keys: ['Ctrl', 'O'],
    badge: 'Ctrl+O',
    labelVi: 'Mở tệp PDF',
    labelEn: 'Open PDF file(s)',
  },
  {
    id: 'save',
    category: 'file',
    keys: ['Ctrl', 'S'],
    badge: 'Ctrl+S',
    labelVi: 'Lưu tài liệu hiện tại',
    labelEn: 'Save active document',
    requiresDocument: true,
  },
  {
    id: 'saveAs',
    category: 'file',
    keys: ['Ctrl', 'Shift', 'S'],
    badge: 'Ctrl+Shift+S',
    labelVi: 'Lưu thành bản sao mới (Save As)',
    labelEn: 'Save a copy as...',
    requiresDocument: true,
  },
  {
    id: 'print',
    category: 'file',
    keys: ['Ctrl', 'P'],
    badge: 'Ctrl+P',
    labelVi: 'In tài liệu',
    labelEn: 'Print document',
    requiresDocument: true,
  },
  {
    id: 'closeTab',
    category: 'file',
    keys: ['Ctrl', 'W'],
    badge: 'Ctrl+W',
    labelVi: 'Đóng tab hiện tại',
    labelEn: 'Close active tab',
    requiresDocument: true,
  },
  {
    id: 'nextTab',
    category: 'file',
    keys: ['Ctrl', 'Tab'],
    badge: 'Ctrl+Tab',
    labelVi: 'Chuyển sang tab kế tiếp (Shift để lùi)',
    labelEn: 'Switch to next tab (Shift for previous)',
    requiresDocument: true,
  },
  {
    id: 'jumpTab',
    category: 'file',
    keys: ['Ctrl', '1–9'],
    badge: 'Ctrl+1..9',
    labelVi: 'Chuyển nhanh tới tab số 1 đến 9',
    labelEn: 'Jump directly to tab 1–9',
    requiresDocument: true,
  },
  {
    id: 'commandPalette',
    category: 'file',
    keys: ['Ctrl', 'K'],
    badge: 'Ctrl+K',
    labelVi: 'Mở Bảng lệnh nhanh (Command Palette)',
    labelEn: 'Open Command Palette',
  },
  {
    id: 'shortcutsHelp',
    category: 'file',
    keys: ['Ctrl', '/'],
    badge: 'Ctrl+/ hoặc ?',
    labelVi: 'Mở Bảng tra cứu phím tắt',
    labelEn: 'Open Keyboard Shortcuts Guide',
  },

  // View, Zoom & Navigation
  {
    id: 'zoomIn',
    category: 'navigation',
    keys: ['Ctrl', '+'],
    badge: 'Ctrl++',
    labelVi: 'Phóng to trang',
    labelEn: 'Zoom in',
    requiresDocument: true,
  },
  {
    id: 'zoomOut',
    category: 'navigation',
    keys: ['Ctrl', '-'],
    badge: 'Ctrl+-',
    labelVi: 'Thu nhỏ trang',
    labelEn: 'Zoom out',
    requiresDocument: true,
  },
  {
    id: 'zoomReset',
    category: 'navigation',
    keys: ['Ctrl', '0'],
    badge: 'Ctrl+0',
    labelVi: 'Đặt tỷ lệ hiển thị 100%',
    labelEn: 'Reset zoom to 100%',
    requiresDocument: true,
  },
  {
    id: 'fitWidth',
    category: 'navigation',
    keys: ['Ctrl', 'Shift', '1'],
    badge: 'Ctrl+Shift+1',
    labelVi: 'Vừa chiều rộng màn hình (Fit Width)',
    labelEn: 'Fit page to width',
    requiresDocument: true,
  },
  {
    id: 'fitPage',
    category: 'navigation',
    keys: ['Ctrl', 'Shift', '2'],
    badge: 'Ctrl+Shift+2',
    labelVi: 'Vừa trọn vẹn 1 trang (Fit Page)',
    labelEn: 'Fit whole page in viewport',
    requiresDocument: true,
  },
  {
    id: 'rotateLeft',
    category: 'navigation',
    keys: ['Ctrl', 'Shift', 'L'],
    badge: 'Ctrl+Shift+L',
    labelVi: 'Xoay góc nhìn sang trái 90°',
    labelEn: 'Rotate view left 90°',
    requiresDocument: true,
  },
  {
    id: 'rotateRight',
    category: 'navigation',
    keys: ['Ctrl', 'Shift', 'R'],
    badge: 'Ctrl+Shift+R',
    labelVi: 'Xoay góc nhìn sang phải 90°',
    labelEn: 'Rotate view right 90°',
    requiresDocument: true,
  },
  {
    id: 'toggleDarkPaper',
    category: 'navigation',
    keys: ['Ctrl', 'Shift', 'D'],
    badge: 'Ctrl+Shift+D',
    labelVi: 'Bật/Tắt chế độ giấy tối Smart Obsidian',
    labelEn: 'Toggle Smart Obsidian Dark Paper',
    requiresDocument: true,
  },
  {
    id: 'splitView',
    category: 'navigation',
    keys: ['Ctrl', '\\'],
    badge: 'Ctrl+\\',
    labelVi: 'Bật/Tắt chia đôi màn hình so sánh',
    labelEn: 'Toggle Split-View comparison',
    requiresDocument: true,
  },
  {
    id: 'presentation',
    category: 'navigation',
    keys: ['F5'],
    badge: 'F5',
    labelVi: 'Bắt đầu trình chiếu toàn màn hình',
    labelEn: 'Start Fullscreen Presentation',
    requiresDocument: true,
  },
  {
    id: 'prevPage',
    category: 'navigation',
    keys: ['['],
    badge: '[',
    labelVi: 'Chuyển về trang trước (hoặc PageUp)',
    labelEn: 'Previous page (or PageUp)',
    requiresDocument: true,
  },
  {
    id: 'nextPage',
    category: 'navigation',
    keys: [']'],
    badge: ']',
    labelVi: 'Chuyển sang trang sau (hoặc PageDown)',
    labelEn: 'Next page (or PageDown)',
    requiresDocument: true,
  },
  {
    id: 'firstLastPage',
    category: 'navigation',
    keys: ['Home', 'End'],
    badge: 'Home / End',
    labelVi: 'Nhảy tới trang đầu / trang cuối',
    labelEn: 'Jump to first / last page',
    requiresDocument: true,
  },
  {
    id: 'goToPage',
    category: 'navigation',
    keys: ['Ctrl', 'G'],
    badge: 'Ctrl+G',
    labelVi: 'Nhảy nhanh tới số trang cụ thể',
    labelEn: 'Go to specific page number',
    requiresDocument: true,
  },
  {
    id: 'search',
    category: 'navigation',
    keys: ['Ctrl', 'F'],
    badge: 'Ctrl+F',
    labelVi: 'Tìm kiếm văn bản / Regex trong PDF',
    labelEn: 'Search text / Regex in PDF',
    requiresDocument: true,
  },
  {
    id: 'searchNext',
    category: 'navigation',
    keys: ['F3'],
    badge: 'F3 / Shift+F3',
    labelVi: 'Kết quả tìm kiếm tiếp theo / trước đó',
    labelEn: 'Next / previous search match',
    requiresDocument: true,
  },

  // Workspace Modes
  {
    id: 'modeView',
    category: 'modes',
    keys: ['Alt', '1'],
    badge: 'Alt+1',
    labelVi: 'Chế độ Đọc (View)',
    labelEn: 'Read / View Mode',
    requiresDocument: true,
  },
  {
    id: 'modeAnnotate',
    category: 'modes',
    keys: ['Alt', '2'],
    badge: 'Alt+2',
    labelVi: 'Chế độ Chú thích (Annotate)',
    labelEn: 'Annotate Mode',
    requiresDocument: true,
  },
  {
    id: 'modeEdit',
    category: 'modes',
    keys: ['Alt', '3'],
    badge: 'Alt+3',
    labelVi: 'Chế độ Sửa nội dung (Edit)',
    labelEn: 'Edit Content Mode',
    requiresDocument: true,
  },
  {
    id: 'modeOrganize',
    category: 'modes',
    keys: ['Alt', '4'],
    badge: 'Alt+4',
    labelVi: 'Chế độ Trang & Bố cục (Organize)',
    labelEn: 'Organize Pages Mode',
    requiresDocument: true,
  },
  {
    id: 'modeForms',
    category: 'modes',
    keys: ['Alt', '5'],
    badge: 'Alt+5',
    labelVi: 'Chế độ Biểu mẫu & Ký (Forms)',
    labelEn: 'Forms & Sign Mode',
    requiresDocument: true,
  },
  {
    id: 'modeSecurity',
    category: 'modes',
    keys: ['Alt', '6'],
    badge: 'Alt+6',
    labelVi: 'Chế độ Bảo mật & OCR (Security)',
    labelEn: 'Security & OCR Mode',
    requiresDocument: true,
  },

  // Single-key Studio Tools
  {
    id: 'toolSelect',
    category: 'tools',
    keys: ['V'],
    badge: 'V',
    labelVi: 'Công cụ Chọn chữ / Đối tượng',
    labelEn: 'Select Text / Object tool',
    requiresDocument: true,
  },
  {
    id: 'toolHand',
    category: 'tools',
    keys: ['H'],
    badge: 'H',
    labelVi: 'Công cụ Bàn tay kéo trang',
    labelEn: 'Hand Pan tool',
    requiresDocument: true,
  },
  {
    id: 'toolMarqueeZoom',
    category: 'tools',
    keys: ['Z'],
    badge: 'Z',
    labelVi: 'Zoom khoanh vùng',
    labelEn: 'Marquee Zoom tool',
    requiresDocument: true,
  },
  {
    id: 'toolHighlight',
    category: 'tools',
    keys: ['M'],
    badge: 'M',
    labelVi: 'Đánh dấu sáng (Highlight)',
    labelEn: 'Highlight Text',
    requiresDocument: true,
  },
  {
    id: 'toolUnderline',
    category: 'tools',
    keys: ['U'],
    badge: 'U',
    labelVi: 'Gạch chân chữ (Underline)',
    labelEn: 'Underline Text',
    requiresDocument: true,
  },
  {
    id: 'toolInk',
    category: 'tools',
    keys: ['P'],
    badge: 'P',
    labelVi: 'Bút vẽ tay tự do (Ink)',
    labelEn: 'Freehand Ink Pen',
    requiresDocument: true,
  },
  {
    id: 'toolEraser',
    category: 'tools',
    keys: ['E'],
    badge: 'E',
    labelVi: 'Cục tẩy nét vẽ',
    labelEn: 'Eraser tool',
    requiresDocument: true,
  },
  {
    id: 'toolAddText',
    category: 'tools',
    keys: ['T'],
    badge: 'T',
    labelVi: 'Thêm hộp văn bản mới',
    labelEn: 'Add Text Box',
    requiresDocument: true,
  },
  {
    id: 'toolEditText',
    category: 'tools',
    keys: ['X'],
    badge: 'X',
    labelVi: 'Chỉnh sửa chữ gốc trực tiếp',
    labelEn: 'Edit Existing PDF Text',
    requiresDocument: true,
  },
  {
    id: 'toolRect',
    category: 'tools',
    keys: ['R'],
    badge: 'R',
    labelVi: 'Vẽ hình chữ nhật',
    labelEn: 'Rectangle shape',
    requiresDocument: true,
  },
  {
    id: 'toolEllipse',
    category: 'tools',
    keys: ['O'],
    badge: 'O',
    labelVi: 'Vẽ hình tròn / Elip',
    labelEn: 'Ellipse / Circle shape',
    requiresDocument: true,
  },
  {
    id: 'toolArrow',
    category: 'tools',
    keys: ['A'],
    badge: 'A',
    labelVi: 'Vẽ mũi tên chỉ dẫn',
    labelEn: 'Arrow tool',
    requiresDocument: true,
  },
  {
    id: 'toolLine',
    category: 'tools',
    keys: ['L'],
    badge: 'L',
    labelVi: 'Vẽ đường thẳng',
    labelEn: 'Line tool',
    requiresDocument: true,
  },
  {
    id: 'toolNote',
    category: 'tools',
    keys: ['N'],
    badge: 'N',
    labelVi: 'Gắn ghi chú dán (Sticky Note)',
    labelEn: 'Sticky Note',
    requiresDocument: true,
  },
  {
    id: 'toolStamp',
    category: 'tools',
    keys: ['S'],
    badge: 'S',
    labelVi: 'Đóng con dấu (Stamp)',
    labelEn: 'Stamp tool',
    requiresDocument: true,
  },
  {
    id: 'toolCrop',
    category: 'tools',
    keys: ['C'],
    badge: 'C',
    labelVi: 'Cắt lề trang (Crop)',
    labelEn: 'Crop Page tool',
    requiresDocument: true,
  },
  {
    id: 'toolMeasure',
    category: 'tools',
    keys: ['D'],
    badge: 'D',
    labelVi: 'Đo khoảng cách bản vẽ',
    labelEn: 'Measure Distance tool',
    requiresDocument: true,
  },

  // Editing & History
  {
    id: 'undo',
    category: 'editing',
    keys: ['Ctrl', 'Z'],
    badge: 'Ctrl+Z',
    labelVi: 'Hoàn tác thao tác vừa làm',
    labelEn: 'Undo last change',
    requiresDocument: true,
  },
  {
    id: 'redo',
    category: 'editing',
    keys: ['Ctrl', 'Y'],
    badge: 'Ctrl+Y / Ctrl+Shift+Z',
    labelVi: 'Làm lại thao tác đã hoàn tác',
    labelEn: 'Redo change',
    requiresDocument: true,
  },
  {
    id: 'duplicate',
    category: 'editing',
    keys: ['Ctrl', 'D'],
    badge: 'Ctrl+D',
    labelVi: 'Nhân bản hộp văn bản đang chọn',
    labelEn: 'Duplicate selected text box',
    requiresDocument: true,
  },
  {
    id: 'deleteSelected',
    category: 'editing',
    keys: ['Del'],
    badge: 'Del / Backspace',
    labelVi: 'Xóa đối tượng đang chọn trên trang',
    labelEn: 'Delete selected object on page',
    requiresDocument: true,
  },
  {
    id: 'escape',
    category: 'editing',
    keys: ['Esc'],
    badge: 'Esc',
    labelVi: 'Đóng hộp thoại / Hủy chọn / Về Chọn chữ',
    labelEn: 'Close modal / Deselect / Return to Select',
  },

  // Studios & Panels
  {
    id: 'toggleLeftDock',
    category: 'studios',
    keys: ['Ctrl', 'B'],
    badge: 'Ctrl+B',
    labelVi: 'Bật/Tắt Ngăn Trái (Trang thu nhỏ & Mục lục)',
    labelEn: 'Toggle Left Navigation Drawer',
    requiresDocument: true,
  },
  {
    id: 'toggleRightDock',
    category: 'studios',
    keys: ['Ctrl', 'I'],
    badge: 'Ctrl+I',
    labelVi: 'Bật/Tắt Ngăn Phải (Thanh Thuộc tính)',
    labelEn: 'Toggle Right Inspector Drawer',
    requiresDocument: true,
  },
  {
    id: 'quickBookmark',
    category: 'studios',
    keys: ['Alt', 'D'],
    badge: 'Alt+D',
    labelVi: 'Thêm nhanh dấu trang tại trang hiện tại',
    labelEn: 'Quick bookmark current page',
    requiresDocument: true,
  },
  {
    id: 'modalOrganizer',
    category: 'studios',
    keys: ['Alt', 'O'],
    badge: 'Alt+O',
    labelVi: 'Mở Trình sắp xếp trang (Page Organizer)',
    labelEn: 'Open Page Organizer',
    requiresDocument: true,
  },
  {
    id: 'modalMergeSplit',
    category: 'studios',
    keys: ['Alt', 'M'],
    badge: 'Alt+M',
    labelVi: 'Mở Studio Gộp & Tách PDF',
    labelEn: 'Open Merge & Split Studio',
  },
  {
    id: 'modalLayout',
    category: 'studios',
    keys: ['Alt', 'W'],
    badge: 'Alt+W',
    labelVi: 'Mở Hình mờ, Đầu trang & Chân trang',
    labelEn: 'Open Watermark & Header/Footer',
    requiresDocument: true,
  },
  {
    id: 'modalSignature',
    category: 'studios',
    keys: ['Alt', 'S'],
    badge: 'Alt+S',
    labelVi: 'Mở Studio Chữ ký điện tử & Ký số',
    labelEn: 'Open Signature & PKCS#7 Studio',
    requiresDocument: true,
  },
  {
    id: 'modalOcr',
    category: 'studios',
    keys: ['Alt', 'R'],
    badge: 'Alt+R',
    labelVi: 'Mở Bộ máy OCR Ngoại tuyến (Việt-Anh)',
    labelEn: 'Open Offline OCR Engine',
    requiresDocument: true,
  },
  {
    id: 'modalConvert',
    category: 'studios',
    keys: ['Alt', 'C'],
    badge: 'Alt+C',
    labelVi: 'Mở Chuyển đổi định dạng & Nén PDF',
    labelEn: 'Open Convert & Compress Studio',
    requiresDocument: true,
  },
  {
    id: 'modalSecurity',
    category: 'studios',
    keys: ['Alt', 'P'],
    badge: 'Alt+P',
    labelVi: 'Mở Bảo mật, Mật khẩu & Metadata',
    labelEn: 'Open Security & Metadata',
    requiresDocument: true,
  },
];

/** Single-key letter -> { tool, optional preferred mode } mapping */
export const SINGLE_KEY_TOOL_MAP: Record<
  string,
  { tool: ActiveTool; mode?: WorkspaceMode }
> = {
  v: { tool: 'select' },
  h: { tool: 'hand' },
  z: { tool: 'marqueeZoom' },
  m: { tool: 'highlight', mode: 'annotate' },
  u: { tool: 'underline', mode: 'annotate' },
  p: { tool: 'ink', mode: 'annotate' },
  e: { tool: 'eraser', mode: 'annotate' },
  t: { tool: 'addText', mode: 'edit' },
  x: { tool: 'editText', mode: 'edit' },
  r: { tool: 'rect', mode: 'annotate' },
  o: { tool: 'ellipse', mode: 'annotate' },
  a: { tool: 'arrow', mode: 'annotate' },
  l: { tool: 'line', mode: 'annotate' },
  n: { tool: 'note', mode: 'annotate' },
  s: { tool: 'stamp', mode: 'annotate' },
  c: { tool: 'crop', mode: 'edit' },
  d: { tool: 'measureDistance' },
};

/** Tool -> single-key hint badge for tooltips */
export const TOOL_SHORTCUT_HINT: Partial<Record<ActiveTool, string>> = {
  select: 'V',
  hand: 'H',
  marqueeZoom: 'Z',
  highlight: 'M',
  underline: 'U',
  ink: 'P',
  eraser: 'E',
  addText: 'T',
  editText: 'X',
  rect: 'R',
  ellipse: 'O',
  arrow: 'A',
  line: 'L',
  note: 'N',
  stamp: 'S',
  crop: 'C',
  measureDistance: 'D',
};

/** Mode -> Alt+N shortcut hint */
export const MODE_SHORTCUT_HINT: Record<WorkspaceMode, string> = {
  view: 'Alt+1',
  annotate: 'Alt+2',
  edit: 'Alt+3',
  organize: 'Alt+4',
  forms: 'Alt+5',
  security: 'Alt+6',
};

export function isEditableEventTarget(target: EventTarget | null): boolean {
  if (!target || typeof target !== 'object') return false;
  const el = target as { tagName?: string; isContentEditable?: boolean };
  const tag = (el.tagName || '').toUpperCase();
  return tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT' || Boolean(el.isContentEditable);
}

export function filterShortcuts(query: string, lang: Language): ShortcutDefinition[] {
  const q = query.trim().toLowerCase();
  if (!q) return KEYBOARD_SHORTCUTS;
  return KEYBOARD_SHORTCUTS.filter((item) => {
    const label = (lang === 'vi' ? item.labelVi : item.labelEn).toLowerCase();
    const otherLabel = (lang === 'vi' ? item.labelEn : item.labelVi).toLowerCase();
    const keysStr = item.keys.join(' ').toLowerCase();
    return (
      label.includes(q) ||
      otherLabel.includes(q) ||
      item.badge.toLowerCase().includes(q) ||
      keysStr.includes(q)
    );
  });
}
