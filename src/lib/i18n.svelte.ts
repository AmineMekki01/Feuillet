// Interface language. English text is the key; French comes from fr.ts.
import { fr } from "./fr";

export type Lang = "en" | "fr";

const stored = typeof localStorage === "undefined" ? null : localStorage.getItem("lang");
const system = typeof navigator !== "undefined" && navigator.language?.toLowerCase().startsWith("fr") ? "fr" : "en";

/** The language in use. Reading it inside a component makes the component follow changes. */
export const language = $state<{ current: Lang }>({ current: stored === "fr" || stored === "en" ? stored : system });

export function setLanguage(lang: Lang) {
  language.current = lang;
  localStorage.setItem("lang", lang);
  document.documentElement.lang = lang;
}

/** `text` in the current language, with `{name}` placeholders filled from `vars`. */
export function t(text: string, vars: Record<string, string | number> = {}): string {
  const template = language.current === "fr" ? (fr[text] ?? text) : text;
  return template.replace(/\{(\w+)\}/g, (whole, key) => (key in vars ? String(vars[key]) : whole));
}

/** Singular or plural wording for a count; `{n}` is the count. French treats 0 as singular. */
export function count(n: number, one: string, many: string, vars: Record<string, string | number> = {}): string {
  const singular = language.current === "fr" ? n < 2 : n === 1;
  return t(singular ? one : many, { n, ...vars });
}

/** Marks a text that is translated later with `t(...)`, so the translation check sees it. */
export function m(text: string): string {
  return text;
}
