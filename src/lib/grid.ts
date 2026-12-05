// Pure list operations behind the page grid.
import type { PageInfo, PageRef } from "./api";

export type GridPage = PageRef & { id: number; info: PageInfo; selected: boolean };

/** Moves the selected items, in their current order, to sit before position `to` (0..length). */
export function moveSelected<T extends { selected: boolean }>(pages: T[], to: number): T[] {
  const rest = (part: T[]) => part.filter((p) => !p.selected);
  return [...rest(pages.slice(0, to)), ...pages.filter((p) => p.selected), ...rest(pages.slice(to))];
}

/** Turns selected items by `delta` degrees (a multiple of 90, may be negative). */
export function rotateSelected<T extends { selected: boolean; rotate: number }>(pages: T[], delta: number): T[] {
  return pages.map((p) => (p.selected ? { ...p, rotate: (p.rotate + delta + 360) % 360 } : p));
}

/** Selects exactly the items between positions `a` and `b`, inclusive, in either direction. */
export function selectRange<T extends { selected: boolean }>(pages: T[], a: number, b: number): T[] {
  const [from, to] = a < b ? [a, b] : [b, a];
  return pages.map((p, i) => ({ ...p, selected: i >= from && i <= to }));
}
