// Downloads the PDFium shared library into src-tauri/resources/pdfium/.
// Runs on `pnpm install`. Build-time only: the app itself never touches the network.
//
//   node scripts/fetch-pdfium.mjs                              current machine
//   node scripts/fetch-pdfium.mjs --target x86_64-apple-darwin  cross build (Rust target triple)
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

// Must match the PDFium API version the `pdfium-render` crate is built for (its `pdfium_latest` feature).
const RELEASE = "chromium/8125";
const SHA256 = {
  "linux-arm64": "8b8818f2ec57d1b213d952ca6d7f0ffeca9d0110487d0e20ad83ba918bc92efa",
  "linux-x64": "e1c3ce6e270cb5e0c20816b379ad9f2c1309972697c505f508de92bf5e7d6659",
  "mac-arm64": "4939bd935ac83ddc09a3a4f038bc43a19cea1660316a3667f26cb07a070e139d",
  "mac-x64": "8a5193535b80c7215d8932f6647ae5097465b6dba2811602c21e120c2af112b0",
  "win-arm64": "d394ba61991fb53f4d87f70988035f337d9e73f2bd2c3c1b966df8c43fcabb05",
  "win-x64": "9a964261760cff52570aabf038ab346d3a5034dd8b30d0d5fe8861235d356b8b",
};
const LIBRARY = {
  mac: ["lib/libpdfium.dylib", "libpdfium.dylib"],
  linux: ["lib/libpdfium.so", "libpdfium.so"],
  win: ["bin/pdfium.dll", "pdfium.dll"],
};

function platform() {
  const i = process.argv.indexOf("--target");
  const triple = i > 0 ? process.argv[i + 1] : undefined;
  const os = triple
    ? ["darwin", "windows", "linux"].find((o) => triple.includes(o))
    : { darwin: "darwin", win32: "windows", linux: "linux" }[process.platform];
  const arch = triple
    ? { x86_64: "x64", aarch64: "arm64" }[triple.split("-")[0]]
    : { x64: "x64", arm64: "arm64" }[process.arch];
  const name = { darwin: "mac", windows: "win", linux: "linux" }[os];
  if (!name || !arch) throw new Error(`No PDFium build for ${triple ?? `${process.platform}-${process.arch}`}`);
  return { os: name, key: `${name}-${arch}` };
}

const { os, key } = platform();
const [member, file] = LIBRARY[os];
const dir = join(dirname(fileURLToPath(import.meta.url)), "..", "src-tauri", "resources", "pdfium");
const dest = join(dir, file);
const stamp = join(dir, ".fetched");
const want = `${RELEASE} ${key} +licenses`;

if (existsSync(dest) && existsSync(stamp) && readFileSync(stamp, "utf8") === want) process.exit(0);

const url = `https://github.com/bblanchon/pdfium-binaries/releases/download/${encodeURIComponent(RELEASE)}/pdfium-${key}.tgz`;
console.log(`Fetching PDFium (${want})`);
const res = await fetch(url);
if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
const archive = Buffer.from(await res.arrayBuffer());
const digest = createHash("sha256").update(archive).digest("hex");
if (digest !== SHA256[key]) throw new Error(`PDFium checksum mismatch for ${key}: got ${digest}`);

const work = mkdtempSync(join(tmpdir(), "pdfium-"));
try {
  writeFileSync(join(work, "pdfium.tgz"), archive);
  // Relative paths + cwd so Windows tar does not read "C:" as a remote host.
  execFileSync("tar", ["-xzf", "pdfium.tgz", member, "LICENSE", "licenses"], { cwd: work, stdio: "inherit" });
  mkdirSync(dir, { recursive: true });
  copyFileSync(join(work, member), dest);
  // PDFium's own license and those of the libraries built into it, shipped beside the library.
  const parts = [`pdfium-binaries (the PDFium build used here)\n\n${readFileSync(join(work, "LICENSE"), "utf8")}`];
  for (const name of readdirSync(join(work, "licenses")).sort()) {
    parts.push(`${name.replace(/\.[^.]+$/, "")} (part of PDFium)\n\n${readFileSync(join(work, "licenses", name), "utf8")}`);
  }
  writeFileSync(join(dir, "pdfium-LICENSE.txt"), parts.join(`\n\n${"-".repeat(72)}\n\n`));
  writeFileSync(stamp, want);
} finally {
  rmSync(work, { recursive: true, force: true });
}
