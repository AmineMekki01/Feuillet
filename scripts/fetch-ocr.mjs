// Downloads what the text-recognition engines need. Runs on `pnpm install`.
// Build-time only: the app itself never touches the network.
//   - PaddleOCR models            -> src-tauri/resources/ocr/
//   - Tesseract engine + languages -> public/tesseract/
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const sha256 = (bytes) => createHash("sha256").update(bytes).digest("hex");

async function fetchInto(dir, name, url, expected) {
  const dest = join(dir, name);
  if (existsSync(dest) && sha256(readFileSync(dest)) === expected) return;
  console.log(`Fetching ${name}`);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  if (sha256(bytes) !== expected) throw new Error(`Checksum mismatch for ${name}: got ${sha256(bytes)}`);
  mkdirSync(dir, { recursive: true });
  writeFileSync(dest, bytes);
}

// PP-OCRv5 mobile: text detector, plus the recogniser and alphabet for Latin scripts.
const paddle = "https://github.com/GreatV/oar-ocr/releases/download/v0.3.0/";
const paddleDir = join(root, "src-tauri", "resources", "ocr");
for (const [name, hash] of [
  ["pp-ocrv5_mobile_det.onnx", "1eb7b4f7ab657ebd1c66d5f79bca7497f29768a2e3c15e52daecbba1a8e4a039"],
  ["latin_pp-ocrv5_mobile_rec.onnx", "e3a6bfeea1c8a01d6fccfd480a0bd363fd907f8c65931e228bb2736f5c3e142f"],
  ["ppocrv5_latin_dict.txt", "ccbcc45730b3fbbd9050c5bc74db6a99067141ef1035e3d14889a84a6b9b1aff"],
]) {
  await fetchInto(paddleDir, name, paddle + name, hash);
}

// Tesseract "fast" language data.
const tessdata = "https://github.com/tesseract-ocr/tessdata_fast/raw/main/";
const langDir = join(root, "public", "tesseract", "lang");
for (const [name, hash] of [
  ["eng.traineddata", "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2"],
  ["fra.traineddata", "ced037562e8c80c13122dece28dd477d399af80911a28791a66a63ac1e3445ca"],
]) {
  await fetchInto(langDir, name, tessdata + name, hash);
}

// Tesseract itself (WebAssembly) comes from the installed npm packages.
const require = createRequire(join(root, "package.json"));
const tesseract = dirname(require.resolve("tesseract.js/package.json"));
const core = dirname(createRequire(join(tesseract, "package.json")).resolve("tesseract.js-core/package.json"));
const coreDir = join(root, "public", "tesseract", "core");
mkdirSync(coreDir, { recursive: true });
copyFileSync(join(tesseract, "dist", "worker.min.js"), join(root, "public", "tesseract", "worker.min.js"));
// Only the LSTM builds: the language data above has no legacy engine in it.
for (const file of readdirSync(core).filter((f) => f.endsWith("-lstm.wasm.js"))) {
  copyFileSync(join(core, file), join(coreDir, file));
}
