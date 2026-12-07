# Feuillet

A free, offline PDF and image toolkit for macOS, Windows and Linux. Everything happens on your computer: no uploads, no server, no account. The app never connects to the internet.

## What it does

| Tool | What you can do |
|---|---|
| Organize | Merge PDFs, reorder, rotate, delete or pull out pages |
| Split | Cut one PDF into several, by page ranges, every N pages, or one file per page |
| Compress | Make PDFs smaller by shrinking the photos and scans inside them |
| Make searchable (OCR) | Read the text in scanned PDFs so you can search, select and copy it |
| Fill and sign | Type on a PDF, tick its boxes, add the date, and place a signature you draw or import |
| Redact | Black out names, bank details or any area of a PDF or image so they are gone from the file, by hand or found automatically |
| Watermark and numbers | Stamp a watermark or page numbers on every page |
| Protect | Add a password, or remove one you know |
| Images to PDF | Put photos or scans into one PDF |
| PDF to images | Save pages as PNG or JPEG |
| Convert images | Change format (JPG, PNG, WebP) or size of many images at once. Reads iPhone photos (HEIC). |

Feuillet never changes your original files. Results are saved as new files.

## Install

Download the installer for your system from the Releases page.

The installers are not code-signed yet, so the first launch shows a warning:

- **macOS**: open System Settings, Privacy & Security, scroll down and choose "Open Anyway".
- **Windows**: on the SmartScreen dialog choose "More info", then "Run anyway".

## Build from source

You need [Rust](https://rustup.rs), Node 24 and [pnpm](https://pnpm.io). On Linux also install the [Tauri system packages](https://tauri.app/start/prerequisites/).

```sh
pnpm install      # also downloads the PDFium library used to draw pages
pnpm tauri dev    # run the app
pnpm tauri build  # make an installer
```

Tests:

```sh
pnpm test
cargo test --manifest-path src-tauri/Cargo.toml
```

## Built with

[Tauri](https://tauri.app), [Svelte](https://svelte.dev), [qpdf](https://qpdf.sourceforge.io) (Apache-2.0), [PDFium](https://pdfium.googlesource.com/pdfium/) (BSD-3-Clause), [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) models run by [ONNX Runtime](https://onnxruntime.ai), [Tesseract](https://github.com/tesseract-ocr/tesseract) and the Rust [image](https://github.com/image-rs/image) crate (MIT/Apache-2.0).

## License

MIT. See [LICENSE](LICENSE). Licenses of the software Feuillet is built on are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and inside the app under "Open-source licenses".
