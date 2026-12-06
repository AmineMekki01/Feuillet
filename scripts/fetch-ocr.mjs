// Downloads what the text-recognition engines need. Runs on `pnpm install`.
// Build-time only: the app itself never touches the network.
//   - PaddleOCR models            -> src-tauri/resources/ocr/
//   - Tesseract engine + languages -> public/tesseract/
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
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

// Linux only: ONNX Runtime itself, the library that runs those models. (On macOS and
// Windows it is linked into the app at build time.) This is Microsoft's official build
// from the Python package, which runs on older systems than the linkable one does.
if (process.platform === "linux") {
  const version = "1.31.0";
  const wheels = {
    x64: [
      "https://files.pythonhosted.org/packages/6c/44/1e9e762b95b7da0a8424913a1ed7c38cdaf88624a3c41ddba24ebac88bc9/onnxruntime-1.31.0-cp312-cp312-manylinux_2_28_x86_64.whl",
      "5e129d6c56abd53e659cb70f00a108d6824086470ff99c2e47a82e5786563db3",
    ],
    arm64: [
      "https://files.pythonhosted.org/packages/53/1a/561b43ca1536d9e81d1785bb8a1a260a9e314ef6d04976ba0411c652bda1/onnxruntime-1.31.0-cp312-cp312-manylinux_2_28_aarch64.whl",
      "35758d7606d578ec5b9d65f6e8a1f488013194c3f6097038a3223cb26d35ef9a",
    ],
  };
  const wheel = wheels[process.arch];
  if (!wheel) throw new Error(`No ONNX Runtime build for linux-${process.arch}`);
  const stamp = join(paddleDir, ".onnxruntime");
  const want = `${version} ${process.arch}`;
  if (!(existsSync(join(paddleDir, "libonnxruntime.so")) && existsSync(stamp) && readFileSync(stamp, "utf8") === want)) {
    const work = mkdtempSync(join(tmpdir(), "onnxruntime-"));
    try {
      await fetchInto(work, "onnxruntime.whl", wheel[0], wheel[1]);
      // A wheel is a zip file.
      const members = [`onnxruntime/capi/libonnxruntime.so.${version}`, "onnxruntime/LICENSE", "onnxruntime/ThirdPartyNotices.txt"];
      execFileSync("unzip", ["-j", "-o", "-q", "onnxruntime.whl", ...members], { cwd: work, stdio: "inherit" });
      copyFileSync(join(work, `libonnxruntime.so.${version}`), join(paddleDir, "libonnxruntime.so"));
      writeFileSync(
        join(paddleDir, "onnxruntime-LICENSE.txt"),
        `${readFileSync(join(work, "LICENSE"), "utf8")}\n\n${readFileSync(join(work, "ThirdPartyNotices.txt"), "utf8")}`,
      );
      writeFileSync(stamp, want);
    } finally {
      rmSync(work, { recursive: true, force: true });
    }
  }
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
