// Page ranges as people type them ("1-3,5,8-"), turned into 0-based page lists.
import { count, t } from "./i18n.svelte";

/** Each comma-separated piece becomes one list (one output file). Pages are 1-based in `text`. */
export function parseRanges(text: string, total: number): { parts: number[][] } | { error: string } {
  const parts: number[][] = [];
  for (const piece of text.split(",").map((p) => p.trim()).filter(Boolean)) {
    const m = /^(\d+)$|^(\d*)\s*-\s*(\d*)$/.exec(piece);
    if (!m || (m[1] === undefined && !m[2] && !m[3])) return { error: t('Could not read "{piece}"', { piece }) };
    // "-3" starts at the first page, "8-" runs to the last.
    const from = Number(m[1] ?? (m[2] || 1));
    const to = Number(m[1] ?? (m[3] || total));
    for (const n of [from, to]) {
      if (n < 1) return { error: t("Pages start at 1") };
      if (n > total) return { error: t("Page {n} does not exist (the file has {pages})", { n, pages: count(total, "{n} page", "{n} pages") }) };
    }
    const step = from <= to ? 1 : -1;
    parts.push(Array.from({ length: Math.abs(to - from) + 1 }, (_, i) => from - 1 + i * step));
  }
  return parts.length ? { parts } : { error: t("Type page numbers, for example 1-3,5") };
}

/** Runs of `n` pages; the last run takes what is left. */
export function everyN(n: number, total: number): number[][] {
  const parts: number[][] = [];
  for (let start = 0; start < total; start += n) {
    parts.push(Array.from({ length: Math.min(n, total - start) }, (_, i) => start + i));
  }
  return parts;
}
