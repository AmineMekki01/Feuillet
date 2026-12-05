import { expect, test } from "vitest";
import { moveSelected, rotateSelected, selectRange } from "./grid";

const make = (spec: string) => [...spec].map((c) => ({ id: c.toLowerCase(), selected: c !== c.toLowerCase(), rotate: 0 }));
const ids = (pages: { id: string }[]) => pages.map((p) => p.id).join("");

test("moveSelected keeps the selection's own order", () => {
  expect(ids(moveSelected(make("aBcDe"), 0))).toBe("bdace");
  expect(ids(moveSelected(make("aBcDe"), 5))).toBe("acebd");
  expect(ids(moveSelected(make("aBcDe"), 2))).toBe("abdce");
  expect(ids(moveSelected(make("aBcDe"), 4))).toBe("acbde");
});

test("moveSelected with nothing selected changes nothing", () => {
  expect(ids(moveSelected(make("abc"), 1))).toBe("abc");
});

test("rotateSelected turns only selected pages and wraps", () => {
  const pages = make("aB");
  pages[1].rotate = 270;
  expect(rotateSelected(pages, 90).map((p) => p.rotate)).toEqual([0, 0]);
  expect(rotateSelected(make("aB"), -90).map((p) => p.rotate)).toEqual([0, 270]);
});

test("selectRange selects between two positions in either direction", () => {
  expect(selectRange(make("abcde"), 3, 1).map((p) => p.selected)).toEqual([false, true, true, true, false]);
});
