# Feuillet

A free, offline PDF and image toolkit for macOS, Windows and Linux. Everything happens on your computer: no uploads, no server, no account. The app never connects to the internet.

![The home screen of Feuillet: a sheet to drop a file on, and the list of tools on the left](docs/screenshot.png)

## How it works

Drop a PDF or an image on the home screen and Feuillet shows the tools that can open it. You can also pick a tool in the sidebar first and add files there.

The app is in English and French, and follows the light or dark mode of your system.

## What it does

| Tool | What you can do |
|---|---|
| Organize | Merge PDFs, reorder, rotate, delete or pull out pages |
| Split | Cut one PDF into several, by page ranges, every N pages, or one file per page |
| Crop and resize | Keep part of a PDF's pages or of a picture, and bring PDF pages to A4, Letter or another paper size |
| Compress | Make PDFs smaller by shrinking the photos and scans inside them, at a chosen strength or just enough to get under a size such as 1 MB |
| Make searchable (OCR) | Read the text in scanned PDFs so you can search, select and copy it |
| Fill and sign | Type on a PDF, tick its boxes, add the date, and place a signature you draw or import. Feuillet can put the signature where the document asks for one, and remembers your name, address and other details so you fill them in one click. |
| Redact | Black out names, bank details or any area of a PDF or image so they are gone from the file, by hand or found automatically. The title and author are removed from a redacted PDF as well. Zoom in to work on small print. |
| Watermark and numbers | Stamp a watermark or page numbers on every page |
| Protect | Add a password, or remove one you know |
| Remove hidden data | Take out the title, author, software and dates, comments, bookmarks, attached files and scripts, and where photos were taken, before you send a PDF |
| Images to PDF | Put photos or scans into one PDF |
| PDF to images | Save pages as PNG or JPEG |
| Convert images | Change the format (JPG, PNG, WebP) of many images at once, resize them by percentage or to an exact size such as 800 × 800, and keep each file under a size. Reads iPhone photos (HEIC). |

Feuillet never changes your original files. Results are saved as new files. Your signature and saved details are kept only on your computer.

## Install

Download the installer for your system from the [Releases page](https://github.com/AmineMekki01/Feuillet/releases).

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

[Tauri](https://tauri.app), [Svelte](https://svelte.dev), [qpdf](https://qpdf.sourceforge.io) (Apache-2.0), [PDFium](https://pdfium.googlesource.com/pdfium/) (BSD-3-Clause), [PaddleOCR](https://github.com/PaddlePaddle/PaddleOCR) models run by [ONNX Runtime](https://onnxruntime.ai), [Tesseract](https://github.com/tesseract-ocr/tesseract) and the Rust [image](https://github.com/image-rs/image) crate (MIT/Apache-2.0). The typefaces are [Instrument Sans](https://github.com/Instrument/instrument-sans) and [Instrument Serif](https://github.com/Instrument/instrument-serif) (OFL-1.1), bundled with the app.

## License

MIT. See [LICENSE](LICENSE). Licenses of the software Feuillet is built on are in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) and inside the app under "Licenses".
