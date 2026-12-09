// The only module that talks to the Rust side.
import { Channel, invoke } from "@tauri-apps/api/core";
import { t } from "./i18n.svelte";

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

export type PageSize = "Fit" | "A4" | "Letter";

/** One page per image, in order. */
export function imagesToPdf(images: string[], size: PageSize, out: string): Promise<void> {
  return invoke("images_to_pdf", { images, size, out });
}

export async function imageThumb(path: string, width: number): Promise<Blob> {
  const bytes = await invoke<ArrayBuffer>("image_thumb", { path, width: Math.round(width) });
  return new Blob([bytes], { type: "image/jpeg" });
}

/** Saves `pages` (0-based; empty means all) as image files. Resolves to the paths written. */
export function pdfToImages(
  source: Source,
  pages: number[],
  dpi: 72 | 150 | 300,
  format: "Png" | "Jpeg",
  outDir: string,
  stem: string,
  onProgress: (p: { done: number; total: number }) => void,
): Promise<string[]> {
  const channel = new Channel<{ done: number; total: number }>();
  channel.onmessage = onProgress;
  return invoke("pdf_to_images", { source, pages, dpi, format, outDir, stem, onProgress: channel });
}

/** Width and height of a picture in pixels, upright. */
export function imageSize(path: string): Promise<[number, number]> {
  return invoke("image_size", { path });
}

export const IMAGE_EXTENSIONS = ["jpg", "jpeg", "png", "webp", "gif", "bmp", "tif", "tiff", "heic", "heif"];

/** One file per entry of `parts` (0-based pages). Resolves to the paths written. */
export function split(source: Source, parts: number[][], outDir: string, stem: string): Promise<string[]> {
  return invoke("split", { source, parts, outDir, stem });
}

/** Progress of a batch, one file at a time. `index` is the position in the list that was sent. */
export type JobEvent =
  | { type: "Started"; index: number }
  | { type: "Progress"; index: number; note: string }
  | { type: "Finished"; index: number; output: string; bytes_in: number; bytes_out: number; note?: string | null }
  | { type: "Skipped"; index: number; reason: string }
  | { type: "Failed"; index: number; error: AppError };

/** Runs a batch command, feeding its per-file events to `onEvent`. */
function batch(command: string, args: Record<string, unknown>, onEvent: (e: JobEvent) => void): Promise<void> {
  const channel = new Channel<JobEvent>();
  channel.onmessage = onEvent;
  return invoke(command, { ...args, onEvent: channel });
}

export function protectBatch(sources: Source[], password: string, outDir: string, onEvent: (e: JobEvent) => void) {
  return batch("protect_batch", { sources, password, outDir }, onEvent);
}

export function unlockBatch(sources: Source[], outDir: string, onEvent: (e: JobEvent) => void) {
  return batch("unlock_batch", { sources, outDir }, onEvent);
}

/** One picture written to `out`: cropped, resized or converted. */
export function convertImageTo(path: string, opts: ConvertOptions, out: string): Promise<void> {
  return invoke("convert_image_to", { path, opts, out });
}

export type Paper = "A3" | "A4" | "A5" | "Letter" | "Legal";

/** `area` is x, y, width, height as fractions of the page. `only_page` crops that page alone. */
export type Reshape = { area: [number, number, number, number] | null; only_page: number | null; paper: Paper | null };

export function reshapePdf(source: Source, how: Reshape, out: string): Promise<void> {
  return invoke("reshape_pdf", { source, how, out });
}

/** What Remove hidden data takes out of a PDF. */
export type HiddenData = { details: boolean; bookmarks: boolean; attachments: boolean; comments: boolean };

export function cleanBatch(sources: Source[], what: HiddenData, outDir: string, onEvent: (e: JobEvent) => void) {
  return batch("clean_batch", { sources, what, outDir }, onEvent);
}

/** How large the written picture is. Fit keeps the proportions inside a box; Fill gives exactly that size. */
export type ImageSize =
  | { Longest: number }
  | { Percent: number }
  | { Fit: { width: number; height: number } }
  | { Fill: { width: number; height: number } };

export type ConvertOptions = {
  format: "Jpeg" | "Png" | "Webp";
  quality: number;
  /** The part to keep: x, y, width, height as fractions of the picture. */
  crop?: [number, number, number, number] | null;
  size: ImageSize | null;
  /** The file must not be larger than this many bytes. */
  max_bytes: number | null;
};

export function convertImagesBatch(images: string[], opts: ConvertOptions, outDir: string, onEvent: (e: JobEvent) => void) {
  return batch("convert_images_batch", { images, opts, outDir }, onEvent);
}

export type StampPosition = "BottomCenter" | "BottomRight" | "BottomLeft" | "TopCenter" | "TopRight" | "TopLeft";
export type Stamp =
  | { kind: "Watermark"; text: string }
  | { kind: "PageNumbers"; position: StampPosition; format: "Number" | "NumberOfTotal" | "PageOfTotal"; first: number };

/** Draws a watermark or page numbers on every page of each file. */
export function stampBatch(sources: Source[], stampWith: Stamp, outDir: string, onEvent: (e: JobEvent) => void) {
  return batch("stamp_batch", { sources, stampWith, outDir }, onEvent);
}

/** A line of recognised text; position in fractions of the page, from its top-left corner. */
export type OcrLine = { text: string; x: number; y: number; w: number; h: number };
export type OcrEngine = "System" | "Paddle" | "Tesseract";

/** Engines this build offers, best first. */
export function ocrEngines(): Promise<OcrEngine[]> {
  return invoke("ocr_engines");
}

/** Reads one page with an engine that runs on the Rust side. */
export function ocrPage(source: Source, page: number, engine: "System" | "Paddle"): Promise<OcrLine[]> {
  return invoke("ocr_page", { source, page, engine });
}

/** One page as a PNG, for the engine that runs in the window. */
export async function ocrPageImage(source: Source, page: number): Promise<Blob> {
  const bytes = await invoke<ArrayBuffer>("ocr_page_image", { source, page });
  return new Blob([bytes], { type: "image/png" });
}

/** Saves `{name}-searchable.pdf` in `outDir`, with `pages[i]` as invisible text over page i. */
export function ocrSave(source: Source, pages: OcrLine[][], outDir: string): Promise<{ output: string; bytes_in: number; bytes_out: number }> {
  return invoke("ocr_save", { source, pages, outDir });
}

/** Saves the recognised text as `{name}.txt` in `outDir`. Resolves to the path written. */
export function ocrSaveText(source: Source, text: string, outDir: string): Promise<string> {
  return invoke("ocr_save_text", { source, text, outDir });
}

/** One copy of the signature: page (0-based) and box in fractions of the page from its top-left. */
export type Placement = { page: number; x: number; y: number; w: number; h: number };

/**
 * Something written on a page. `x`, `y` are fractions of the page from its top-left: for
 * text, where the first line starts, on the line the letters sit on; for a tick or cross,
 * the top-left corner of its square. `size` is in points.
 */
export type Mark = { page: number; kind: "Text" | "Check" | "Cross"; x: number; y: number; size: number; text: string };

/** Saves a copy of the PDF with the marks written on it and the signature (PNG bytes), if any, at each placement. */
export function signPdf(source: Source, image: Uint8Array | null, placements: Placement[], marks: Mark[], out: string): Promise<void> {
  return invoke("sign_pdf", { source, image: image && Array.from(image), placements, marks, out });
}

/** Where the PDF asks for a signature: a box for a picture `ratio` times as wide as tall next to each such label. */
export function findSignatureSpots(source: Source, ratio: number): Promise<Placement[]> {
  return invoke("find_signature_spots", { source, ratio });
}

/** A photo or scan of a signature with the paper removed, as a PNG. */
export async function signatureFromImage(path: string): Promise<Blob> {
  const bytes = await invoke<ArrayBuffer>("signature_from_image", { path });
  return new Blob([bytes], { type: "image/png" });
}

export type RedactKind = "Bank" | "Card" | "Email" | "Phone" | "SocialSecurity" | "Name" | "Address" | "Date" | "Document";

/** Areas over everything of the given kinds, and over the given words, in the whole PDF. */
export function redactFind(source: Source, kinds: RedactKind[], words: string[]): Promise<Placement[]> {
  return invoke("redact_find", { source, kinds, words });
}

/** The same search in a picture, whose text is read first. */
export function redactFindImage(path: string, kinds: RedactKind[], words: string[]): Promise<Placement[]> {
  return invoke("redact_find_image", { path, kinds, words });
}

/** Saves a copy of the PDF where every area is blacked out with nothing underneath. */
export function redactPdf(source: Source, areas: Placement[], out: string): Promise<void> {
  return invoke("redact_pdf", { source, areas, out });
}

/** Saves a copy of a picture with every area blacked out: a JPEG if `out` ends in .jpg, else a PNG. */
export function redactImage(path: string, areas: Placement[], out: string): Promise<void> {
  return invoke("redact_image", { path, areas, out });
}

export type CompressLevel = "Light" | "Balanced" | "Strong";

/** With `maxBytes`, the level is ignored: the gentlest setting that gets under that size is used. */
export function compressBatch(
  sources: Source[],
  level: CompressLevel,
  maxBytes: number | null,
  outDir: string,
  onEvent: (e: JobEvent) => void,
) {
  return batch("compress_batch", { sources, level, maxBytes, outDir }, onEvent);
}

export function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value < 10 ? value.toFixed(1) : Math.round(value)} ${units[unit]}`;
}

export function isAppError(e: unknown): e is AppError {
  return typeof e === "object" && e !== null && "kind" in e && "message" in e;
}

/** Text to show a person for anything a command threw. */
export function errorText(e: unknown): string {
  if (!isAppError(e)) return String(e);
  const name = e.path ? fileName(e.path) : "";
  switch (e.kind) {
    case "NeedsPassword":
      return t("{name} needs a password", { name });
    case "WrongPassword":
      return t("Wrong password for {name}", { name });
    case "NotAPdf":
      return t("{name} is not a readable PDF", { name });
    case "NotAnImage":
      return t("{name} is not a readable image", { name });
    case "OutputIsInput":
      return t("This would overwrite {name}, a file you opened. Choose a different name or folder.", { name });
    case "Empty":
      return t("Nothing to write");
    default:
      // Rarer messages come from the Rust side as they are, in English.
      return e.message;
  }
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

/** Asks for `source`'s password and stores it. Resolves to false if the person cancels. */
export async function promptPassword(source: Source, wrong: boolean): Promise<boolean> {
  const password = await askPassword(fileName(source.path), wrong);
  if (password !== null) source.password = password;
  return password !== null;
}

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
