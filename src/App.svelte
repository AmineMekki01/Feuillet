<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import type { Component } from "svelte";
  import { language, m, setLanguage, t } from "./lib/i18n.svelte";
  import PasswordDialog from "./lib/PasswordDialog.svelte";
  import ToolIcon from "./lib/ToolIcon.svelte";
  import Compress from "./tools/Compress.svelte";
  import ConvertImages from "./tools/ConvertImages.svelte";
  import ImagesToPdf from "./tools/ImagesToPdf.svelte";
  import Ocr from "./tools/Ocr.svelte";
  import Organize from "./tools/Organize.svelte";
  import PdfToImages from "./tools/PdfToImages.svelte";
  import Protect from "./tools/Protect.svelte";
  import Redact from "./tools/Redact.svelte";
  import Sign from "./tools/Sign.svelte";
  import Split from "./tools/Split.svelte";
  import Stamp from "./tools/Stamp.svelte";

  type Tool = { id: string; name: string; blurb: string; component: Component };
  const tools: Tool[] = [
    { id: "organize", name: m("Organize"), blurb: m("Merge files, reorder, rotate, delete or pull out pages."), component: Organize },
    { id: "split", name: m("Split"), blurb: m("Cut one PDF into several files."), component: Split },
    { id: "compress", name: m("Compress"), blurb: m("Make PDFs smaller by shrinking their photos and scans."), component: Compress },
    { id: "ocr", name: m("Make searchable (OCR)"), blurb: m("Read the text in scanned PDFs so you can search and copy it."), component: Ocr },
    { id: "sign", name: m("Fill and sign"), blurb: m("Type on a PDF, tick its boxes and add your signature."), component: Sign },
    { id: "redact", name: m("Redact"), blurb: m("Black out names, bank details or any area of a PDF or image, for good."), component: Redact },
    { id: "stamp", name: m("Watermark and numbers"), blurb: m("Stamp a watermark or page numbers on every page."), component: Stamp },
    { id: "protect", name: m("Protect"), blurb: m("Add a password, or remove one you know."), component: Protect },
    { id: "images-to-pdf", name: m("Images to PDF"), blurb: m("Put photos or scans into one PDF."), component: ImagesToPdf },
    { id: "pdf-to-images", name: m("PDF to images"), blurb: m("Save pages as PNG or JPEG pictures."), component: PdfToImages },
    { id: "convert-images", name: m("Convert images"), blurb: m("Change format or size of many images at once."), component: ConvertImages },
  ];

  let current = $state<string | null>(null);

  let licenses: HTMLDialogElement;
  let notices = $state("");
  async function showLicenses() {
    // Half a megabyte of text: load it only when someone asks.
    notices ||= (await import("../THIRD-PARTY-NOTICES.md?raw")).default;
    licenses.showModal();
  }
  const tool = $derived(tools.find((candidate) => candidate.id === current));
</script>

{#if tool}
  <header class="bar">
    <button class="quiet" onclick={() => (current = null)}>{t("‹ All tools")}</button>
    <h1>{t(tool.name)}</h1>
  </header>
  <tool.component />
{:else}
  <main class="home">
    <h1>Feuillet</h1>
    <p class="soft">{t("Work on PDFs and images. Nothing leaves this computer.")}</p>
    <ul>
      {#each tools as tool (tool.id)}
        <li>
          <button class="card" onclick={() => (current = tool.id)}>
            <ToolIcon id={tool.id} />
            <strong>{t(tool.name)}</strong>
            <span class="soft">{t(tool.blurb)}</span>
          </button>
        </li>
      {/each}
    </ul>
    <footer class="soft">
      {#await getVersion() then version}
        {t("Feuillet {version}. It never connects to the internet: your files stay on this computer.", { version })}
      {/await}
      <button class="quiet" onclick={showLicenses}>{t("Open-source licenses")}</button>
      <button class="quiet" onclick={() => setLanguage(language.current === "fr" ? "en" : "fr")}>
        {language.current === "fr" ? "English" : "Français"}
      </button>
    </footer>
  </main>
{/if}

<dialog class="licenses" bind:this={licenses}>
  <div class="row">
    <h2>{t("Open-source licenses")}</h2>
    <span class="grow"></span>
    <button onclick={() => licenses.close()}>{t("Close")}</button>
  </div>
  <pre>{notices}</pre>
</dialog>

<PasswordDialog />

<style>
  .bar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
    background: var(--sheet);
  }
  .bar h1 { font-size: 17px; }

  .home { padding: 40px 48px; overflow: auto; flex: 1; }
  .home h1 { font-size: 40px; line-height: 1.1; letter-spacing: -0.02em; }
  .home > p { margin-top: 6px; font-size: 17px; }
  ul {
    list-style: none;
    padding: 0;
    margin: 32px 0 0;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(210px, 1fr));
    gap: 20px;
  }
  /* Each tool is a sheet lying on the desk. */
  .card {
    width: 100%;
    height: 100%;
    display: grid;
    gap: 6px;
    justify-items: start;
    align-content: start;
    text-align: left;
    padding: 18px;
    border: 0;
    border-radius: 2px;
    background: var(--sheet);
    box-shadow: var(--lift);
    transition: transform 0.12s ease;
  }
  footer { margin-top: 40px; font-size: 13px; }
  footer button { font-size: inherit; padding: 2px 6px; text-decoration: underline; }
  .licenses {
    width: min(760px, 92vw);
    height: 84vh;
    padding: 16px;
    border: 1px solid var(--line);
    border-radius: 8px;
    background: var(--sheet);
    color: var(--ink);
  }
  .licenses[open] { display: flex; flex-direction: column; gap: 12px; }
  .licenses::backdrop { background: rgb(23 33 42 / 0.45); }
  .licenses h2 { font-size: 17px; }
  .licenses pre {
    flex: 1;
    margin: 0;
    overflow: auto;
    white-space: pre-wrap;
    font: 12px/1.5 ui-monospace, Menlo, Consolas, monospace;
    -webkit-user-select: text;
    user-select: text;
  }
  .card:hover { transform: translateY(-2px) rotate(-0.4deg); }
  .card strong { font-size: 17px; margin-top: 6px; }
</style>
