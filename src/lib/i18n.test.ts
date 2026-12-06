import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { afterEach, expect, test } from "vitest";
import { fr } from "./fr";
import { count, language, t } from "./i18n.svelte";

afterEach(() => {
  language.current = "en";
});

/** Every text handed to t(), count() or m() anywhere in src. */
function textsInSource(): string[] {
  const files = (dir: string): string[] =>
    readdirSync(dir, { withFileTypes: true }).flatMap((entry) =>
      entry.isDirectory() ? files(join(dir, entry.name)) : /\.(svelte|ts)$/.test(entry.name) && !entry.name.endsWith(".test.ts") ? [join(dir, entry.name)] : [],
    );
  const found = new Set<string>();
  const literal = `"((?:[^"\\\\]|\\\\.)*)"|'((?:[^'\\\\]|\\\\.)*)'`;
  for (const file of files(join(__dirname, ".."))) {
    const source = readFileSync(file, "utf8");
    for (const match of source.matchAll(new RegExp(`\\b[tm]\\(\\s*(?:${literal})`, "g"))) found.add(match[1] ?? match[2]);
    for (const match of source.matchAll(/\bcount\([^,()]+,\s*"([^"]+)",\s*"([^"]+)"/g)) {
      found.add(match[1]);
      found.add(match[2]);
    }
  }
  return [...found].map((text) => text.replace(/\\(.)/g, "$1"));
}

test("every interface text has a French translation", () => {
  const texts = textsInSource();
  expect(texts.length).toBeGreaterThan(100);
  expect(texts.filter((text) => !(text in fr))).toEqual([]);
});

test("translations keep the placeholders of the English text", () => {
  const holes = (text: string) => [...text.matchAll(/\{(\w+)\}/g)].map((hole) => hole[1]).sort();
  const broken = Object.entries(fr).filter(([english, french]) => holes(english).join() !== holes(french).join());
  expect(broken).toEqual([]);
});

test("t fills placeholders and follows the language", () => {
  expect(t("Saved {name}", { name: "a.pdf" })).toBe("Saved a.pdf");
  language.current = "fr";
  expect(t("Saved {name}", { name: "a.pdf" })).toBe("a.pdf enregistré");
  expect(t("Not in the dictionary")).toBe("Not in the dictionary");
});

test("count picks singular and plural by each language's rule", () => {
  expect([0, 1, 2].map((n) => count(n, "{n} page", "{n} pages"))).toEqual(["0 pages", "1 page", "2 pages"]);
  language.current = "fr";
  expect([0, 1, 2].map((n) => count(n, "{n} file", "{n} files"))).toEqual(["0 fichier", "1 fichier", "2 fichiers"]);
});
