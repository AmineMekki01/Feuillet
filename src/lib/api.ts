// The only module that talks to the Rust side.
import { invoke } from "@tauri-apps/api/core";

export type Source = { path: string; password?: string };
export type PageInfo = { width: number; height: number; rotation: number };
export type PdfInfo = { pages: PageInfo[]; encrypted: boolean };
export type AppError = { kind: string; message: string; path: string | null };

export function pdfInfo(source: Source): Promise<PdfInfo> {
  return invoke("pdf_info", { source });
}

export async function renderThumb(source: Source, page: number, width: number): Promise<Blob> {
  const bytes = await invoke<ArrayBuffer>("render_thumb", { source, page, width: Math.round(width) });
  return new Blob([bytes], { type: "image/jpeg" });
}

export type PageRef = { source: number; page: number; rotate: number };

/** Writes `pages`, in order, into one new PDF at `out`. */
export function assemble(sources: Source[], pages: PageRef[], out: string): Promise<void> {
  return invoke("assemble", { sources, pages, out });
}

/** One file per entry of `parts` (0-based pages). Resolves to the paths written. */
export function split(source: Source, parts: number[][], outDir: string, stem: string): Promise<string[]> {
  return invoke("split", { source, parts, outDir, stem });
}

export function isAppError(e: unknown): e is AppError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** Text to show a person for anything a command threw. */
export function errorText(e: unknown): string {
  return isAppError(e) ? e.message : String(e);
}

export function fileName(path: string): string {
  return path.split(/[\\/]/).pop() ?? path;
}

export function folderOf(path: string): string {
  return path.replace(/[\\/][^\\/]*$/, "");
}

export function joinPath(folder: string, name: string): string {
  return folder + (folder.includes("\\") ? "\\" : "/") + name;
}

/** File name without its extension. */
export function stem(path: string): string {
  return fileName(path).replace(/\.[^.]+$/, "");
}

export function extension(path: string): string {
  return /\.([^.\\/]+)$/.exec(path)?.[1].toLowerCase() ?? "";
}

type PasswordPrompt = (fileName: string, wrong: boolean) => Promise<string | null>;
let askPassword: PasswordPrompt = async () => null;

/** PasswordDialog registers itself here once, at startup. */
export function setPasswordPrompt(prompt: PasswordPrompt) {
  askPassword = prompt;
}

/**
 * Runs `fn(source)`. If the file needs a password (or the one given is wrong), asks for
 * it, stores it on `source`, and tries again. Rejects with kind "Cancelled" if the
 * person closes the prompt.
 */
export async function withPassword<T>(source: Source, fn: (s: Source) => Promise<T>): Promise<T> {
  for (;;) {
    try {
      return await fn(source);
    } catch (e) {
      if (!isAppError(e) || (e.kind !== "NeedsPassword" && e.kind !== "WrongPassword")) throw e;
      const password = await askPassword(fileName(source.path), e.kind === "WrongPassword");
      if (password === null) {
        throw { kind: "Cancelled", message: "Cancelled", path: source.path } satisfies AppError;
      }
      source.password = password;
    }
  }
}
