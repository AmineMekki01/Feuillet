<script lang="ts">
  import { getVersion } from "@tauri-apps/api/app";
  import type { Component } from "svelte";
  import { extension, fileName, IMAGE_EXTENSIONS } from "./lib/api";
  import DropZone from "./lib/DropZone.svelte";
  import { handoff } from "./lib/handoff";
  import { count, language, m, setLanguage, t } from "./lib/i18n.svelte";
  import PasswordDialog from "./lib/PasswordDialog.svelte";
  import ToolIcon from "./lib/ToolIcon.svelte";
  import Compress from "./tools/Compress.svelte";
  import ConvertImages from "./tools/ConvertImages.svelte";
  import ImagesToPdf from "./tools/ImagesToPdf.svelte";
  import Ocr from "./tools/Ocr.svelte";
  import Organize from "./tools/Organize.svelte";
  import PdfToImages from "./tools/PdfToImages.svelte";
  import Protect from "./tools/Protect.svelte";
  import Clean from "./tools/Clean.svelte";
  import Crop from "./tools/Crop.svelte";
  import Redact from "./tools/Redact.svelte";
  import Sign from "./tools/Sign.svelte";
  import Split from "./tools/Split.svelte";
  import Stamp from "./tools/Stamp.svelte";

  type Tool = { id: string; name: string; blurb: string; accept: string[]; component: Component };
  const PDF = ["pdf"];
  const groups: { name: string; tools: Tool[] }[] = [
    {
      name: m("Pages"),
      tools: [
        { id: "organize", name: m("Organize"), blurb: m("Merge files, reorder, rotate, delete or pull out pages."), accept: PDF, component: Organize },
        { id: "split", name: m("Split"), blurb: m("Cut one PDF into several files."), accept: PDF, component: Split },
        { id: "crop", name: m("Crop and resize"), blurb: m("Keep part of a PDF's pages or of a picture, and bring it to the size you need."), accept: [...PDF, ...IMAGE_EXTENSIONS], component: Crop },
      ],
    },
    {
      name: m("Mark up"),
      tools: [
        { id: "sign", name: m("Fill and sign"), blurb: m("Type on a PDF, tick its boxes and add your signature."), accept: PDF, component: Sign },
        { id: "redact", name: m("Redact"), blurb: m("Black out names, bank details or any area of a PDF or image, for good."), accept: [...PDF, ...IMAGE_EXTENSIONS], component: Redact },
        { id: "stamp", name: m("Watermark and numbers"), blurb: m("Stamp a watermark or page numbers on every page."), accept: PDF, component: Stamp },
      ],
    },
    {
      name: m("Prepare"),
      tools: [
        { id: "compress", name: m("Compress"), blurb: m("Make PDFs smaller by shrinking their photos and scans."), accept: PDF, component: Compress },
        { id: "ocr", name: m("Make searchable (OCR)"), blurb: m("Read the text in scanned PDFs so you can search and copy it."), accept: PDF, component: Ocr },
        { id: "protect", name: m("Protect"), blurb: m("Add a password, or remove one you know."), accept: PDF, component: Protect },
        { id: "clean", name: m("Remove hidden data"), blurb: m("Take out the author's name, comments, bookmarks and attached files before you send a PDF."), accept: PDF, component: Clean },
      ],
    },
    {
      name: m("Images"),
      tools: [
        { id: "images-to-pdf", name: m("Images to PDF"), blurb: m("Put photos or scans into one PDF."), accept: IMAGE_EXTENSIONS, component: ImagesToPdf },
        { id: "pdf-to-images", name: m("PDF to images"), blurb: m("Save pages as PNG or JPEG pictures."), accept: PDF, component: PdfToImages },
        { id: "convert-images", name: m("Convert images"), blurb: m("Change format or size of many images at once."), accept: IMAGE_EXTENSIONS, component: ConvertImages },
      ],
    },
  ];
  const tools = groups.flatMap((group) => group.tools);

  let current = $state<string | null>(null);
  /** Files dropped on the home screen, until a tool is picked for them. */
  let dropped = $state<string[]>([]);
  const takes = (tool: Tool) => dropped.some((path) => tool.accept.includes(extension(path)));
  const fitting = $derived(tools.filter(takes));

  /** Opens a tool, handing it the dropped files it can use. */
  function openTool(tool: Tool) {
    handoff.paths = dropped.filter((path) => tool.accept.includes(extension(path)));
    dropped = [];
    current = tool.id;
  }
  function home() {
    current = null;
    dropped = [];
  }

  let licenses: HTMLDialogElement;
  let notices = $state("");
  async function showLicenses() {
    // Half a megabyte of text: load it only when someone asks.
    notices ||= (await import("../THIRD-PARTY-NOTICES.md?raw")).default;
    licenses.showModal();
  }
  const tool = $derived(tools.find((candidate) => candidate.id === current));
</script>

<div class="shell">
  <nav aria-label={t("Tools")}>
    <button class="quiet brand" onclick={home}>Feuillet</button>
    {#each groups as group (group.name)}
      <div class="group">
        <span class="soft">{t(group.name)}</span>
        {#each group.tools as item (item.id)}
          <button class="quiet" class:on={item.id === current} aria-current={item.id === current ? "page" : undefined} aria-label={t(item.name)} title={t(item.name)} onclick={() => openTool(item)}>
            <ToolIcon id={item.id} />
            <span>{t(item.name)}</span>
          </button>
        {/each}
      </div>
    {/each}
    <span class="grow"></span>
    <footer class="soft">
      <p>{t("Works offline. Your files stay on this computer.")}</p>
      <div class="row">
        <button class="quiet" onclick={() => setLanguage(language.current === "fr" ? "en" : "fr")}>
          {language.current === "fr" ? "English" : "Français"}
        </button>
        <button class="quiet" onclick={showLicenses}>{t("Licenses")}</button>
        <span class="grow"></span>
        {#await getVersion() then version}<span>{version}</span>{/await}
      </div>
    </footer>
  </nav>

  <div class="main">
    {#if tool}
      <header class="head">
        <h1>{t(tool.name)}</h1>
        <p class="soft">{t(tool.blurb)}</p>
      </header>
      {#key tool.id}<tool.component />{/key}
    {:else if dropped.length}
      <main class="picked">
        <header class="row">
          <span class="leaf" aria-hidden="true"></span>
          <div class="grow">
            <h1>{fileName(dropped[0])}</h1>
            {#if dropped.length > 1}<p class="soft">{count(dropped.length - 1, "and {n} other file", "and {n} other files")}</p>{/if}
          </div>
          <button onclick={() => (dropped = [])}>{t("Choose another")}</button>
        </header>
        <h2>{dropped.length > 1 ? t("What do you want to do with them?") : t("What do you want to do with it?")}</h2>
        <ul>
          {#each fitting as item (item.id)}
            <li>
              <button class="choice" onclick={() => openTool(item)}>
                <ToolIcon id={item.id} />
                <span><strong>{t(item.name)}</strong><span class="soft">{t(item.blurb)}</span></span>
              </button>
            </li>
          {/each}
        </ul>
        <p class="soft">{t("The original is never changed. Each tool saves a new file.")}</p>
      </main>
    {:else}
      <main class="home">
        <DropZone
          accept={["pdf", ...IMAGE_EXTENSIONS]}
          label={t("a PDF or an image")}
          hint={t("Then choose what to do with it. Several files at once work too.")}
          onfiles={(paths) => (dropped = paths)}
        />
        <p class="soft">{t("Or pick a tool on the left and add files there.")}</p>
      </main>
    {/if}
  </div>
</div>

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
  .shell { flex: 1; min-height: 0; display: flex; }
  nav {
    flex: none;
    width: 246px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 16px 12px 12px;
    background: var(--sheet);
    border-right: 1px solid var(--line);
    overflow-y: auto;
    /* A scrollbar that appears in a short window must not squeeze the names onto two lines. */
    scrollbar-width: thin;
  }
  nav .group button { min-height: 32px; }
  nav button { display: flex; align-items: center; gap: 10px; width: 100%; text-align: left; padding: 0 10px; }
  nav .brand { font: 30px/1.2 var(--serif); width: auto; align-self: start; }
  .group { display: grid; gap: 1px; }
  .group > span { font-size: 12px; padding: 0 10px 3px; }
  nav footer { display: grid; gap: 6px; padding: 10px 10px 0; border-top: 1px solid var(--line); font-size: 12px; }
  nav footer button { width: auto; min-height: 24px; padding: 0; font-size: inherit; text-decoration: underline; color: inherit; }
  nav footer button:hover:not(:disabled) { background: none; color: var(--ink); }

  /* In a narrow window the sidebar keeps its pictures only. */
  @media (max-width: 920px) {
    nav { width: 68px; align-items: center; }
    nav .brand { display: block; width: 20px; padding: 0; overflow: hidden; white-space: nowrap; }
    .group > span, .group button span, nav footer { display: none; }
    .group { padding-top: 8px; border-top: 1px solid var(--line); }
    nav .group button { width: 44px; padding: 0; justify-content: center; }
  }

  .main { flex: 1; min-width: 0; display: flex; flex-direction: column; }
  h1 { font: 32px/1.1 var(--serif); }
  .head { padding: 20px 28px 0; }
  .head p { margin-top: 4px; }

  .home { flex: 1; overflow: auto; display: grid; align-content: center; justify-items: center; gap: 22px; padding: 28px; }
  .home :global(.zone) { margin: 0; width: 100%; }
  .home > p { font-size: 13px; }

  .picked { flex: 1; overflow: auto; display: grid; align-content: start; gap: 14px; padding: 24px 28px; }
  .picked header { flex-wrap: nowrap; gap: 16px; margin-bottom: 10px; }
  .picked header div { min-width: 0; }
  .picked h1 { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  /* A small sheet standing for the file. */
  .leaf {
    flex: none;
    width: 40px;
    height: 54px;
    background:
      linear-gradient(var(--marker), var(--marker)) 7px 30px / 22px 8px no-repeat,
      repeating-linear-gradient(var(--line) 0 2px, transparent 2px 7px) 7px 9px / 26px 16px no-repeat,
      var(--sheet);
    box-shadow: var(--lift);
  }
  ul { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 10px; }
  .choice { display: flex; align-items: center; gap: 14px; width: 100%; height: 100%; padding: 12px 14px; border-radius: 8px; text-align: left; }
  .choice > span { display: grid; min-width: 0; }
  .choice .soft { font-size: 13px; }
  .picked > p { font-size: 13px; }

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
</style>
