import { describe, expect, it } from 'vitest';
import {
  filterShortcuts,
  isEditableEventTarget,
  KEYBOARD_SHORTCUTS,
  MODE_SHORTCUT_HINT,
  SHORTCUT_CATEGORIES,
  SINGLE_KEY_TOOL_MAP,
  TOOL_SHORTCUT_HINT,
} from '@/services/shortcuts/shortcutRegistry';

describe('MinPDF Keyboard Shortcut Registry', () => {
  it('has unique IDs and non-conflicting single-key tool bindings', () => {
    const ids = KEYBOARD_SHORTCUTS.map((s) => s.id);
    expect(new Set(ids).size).toBe(ids.length);

    // Every single-key tool mapping must be lowercase single character and match TOOL_SHORTCUT_HINT
    for (const [key, binding] of Object.entries(SINGLE_KEY_TOOL_MAP)) {
      expect(key).toMatch(/^[a-z]$/);
      expect(TOOL_SHORTCUT_HINT[binding.tool]?.toLowerCase()).toBe(key);
    }

    // Every shortcut category referenced by entries must exist in SHORTCUT_CATEGORIES
    const validCategories = new Set(SHORTCUT_CATEGORIES.map((c) => c.id));
    for (const entry of KEYBOARD_SHORTCUTS) {
      expect(validCategories.has(entry.category)).toBe(true);
      expect(entry.keys.length).toBeGreaterThan(0);
      expect(entry.labelVi.length).toBeGreaterThan(0);
      expect(entry.labelEn.length).toBeGreaterThan(0);
    }

    // All 6 workspace modes must have Alt+1..Alt+6 hints
    expect(Object.keys(MODE_SHORTCUT_HINT)).toHaveLength(6);
  });

  it('filters shortcuts across Vietnamese, English, and keycaps', () => {
    expect(filterShortcuts('', 'vi').length).toBe(KEYBOARD_SHORTCUTS.length);

    const byVi = filterShortcuts('đánh dấu sáng', 'vi');
    expect(byVi.some((s) => s.id === 'toolHighlight')).toBe(true);

    const byEn = filterShortcuts('rotate', 'vi');
    expect(byEn.some((s) => s.id === 'rotateLeft')).toBe(true);
    expect(byEn.some((s) => s.id === 'rotateRight')).toBe(true);

    const byKey = filterShortcuts('Ctrl+Shift+D', 'en');
    expect(byKey.some((s) => s.id === 'toggleDarkPaper')).toBe(true);
  });

  it('detects editable targets cleanly to prevent hijacking text input', () => {
    expect(isEditableEventTarget({ tagName: 'INPUT' } as unknown as EventTarget)).toBe(true);
    expect(isEditableEventTarget({ tagName: 'TEXTAREA' } as unknown as EventTarget)).toBe(true);
    expect(isEditableEventTarget({ tagName: 'SELECT' } as unknown as EventTarget)).toBe(true);
    expect(
      isEditableEventTarget({ tagName: 'DIV', isContentEditable: true } as unknown as EventTarget)
    ).toBe(true);
    expect(isEditableEventTarget({ tagName: 'DIV', isContentEditable: false } as unknown as EventTarget)).toBe(
      false
    );
    expect(isEditableEventTarget(null)).toBe(false);
  });
});
