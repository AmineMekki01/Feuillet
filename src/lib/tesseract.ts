// The Tesseract engine, running as WebAssembly inside the window. Everything it needs is
// shipped with the app under /tesseract (see scripts/fetch-ocr.mjs); nothing is downloaded.
import type { Worker } from "tesseract.js";
import type { OcrLine } from "./api";

let worker: Promise<Worker> | undefined;

function start(): Promise<Worker> {
  return import("tesseract.js").then(({ createWorker }) =>
    createWorker(["eng", "fra"], 1, {
      workerPath: "/tesseract/worker.min.js",
      corePath: "/tesseract/core",
      langPath: "/tesseract/lang",
      gzip: false,
      cacheMethod: "none",
      workerBlobURL: false,
    }),
  );
}

/** Reads the text in one page image. The engine starts on first use and is then kept. */
export async function readWithTesseract(image: Blob): Promise<OcrLine[]> {
  worker ??= start();
  // If starting failed (a missing file, say), let the next attempt try again.
  const engine = await worker.catch((e) => {
    worker = undefined;
    throw e;
  });
  const { width, height } = await createImageBitmap(image);
  const { data } = await engine.recognize(image, {}, { blocks: true });
  return (data.blocks ?? [])
    .flatMap((block) => block.paragraphs.flatMap((paragraph) => paragraph.lines))
    .map((line) => ({
      text: line.text.trim(),
      x: line.bbox.x0 / width,
      y: line.bbox.y0 / height,
      w: (line.bbox.x1 - line.bbox.x0) / width,
      h: (line.bbox.y1 - line.bbox.y0) / height,
    }))
    .filter((line) => line.text !== "" && line.w > 0 && line.h > 0);
}
