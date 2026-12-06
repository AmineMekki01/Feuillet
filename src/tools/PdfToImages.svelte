<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { errorText, fileName, folderOf, isAppError, pdfInfo, pdfToImages, stem, withPassword, type Source } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { count, t } from "../lib/i18n.svelte";
  import { parseRanges } from "../lib/ranges";

  let source = $state<Source | null>(null);
  let total = $state(0);
  let format = $state<"Png" | "Jpeg">("Png");
  let dpi = $state<72 | 150 | 300>(150);
  let which = $state<"all" | "some">("all");
  let text = $state("");
  let outDir = $state("");
  let busy = $state(false);
  let progress = $state({ done: 0, total: 0 });
  let problem = $state("");
  let written = $state<string[]>([]);

  const chosen = $derived.by((): { pages: number[] } | { error: string } => {
    if (which === "all") return { pages: [] };
    const parsed = parseRanges(text, total);
    return "parts" in parsed ? { pages: parsed.parts.flat() } : parsed;
  });

  async function load([path]: string[]) {
    const next: Source = { path };
    problem = "";
    written = [];
    try {
      total = (await withPassword(next, pdfInfo)).pages.length;
      source = next;
      outDir = folderOf(path);
    } catch (e) {
      if (!(isAppError(e) && e.kind === "Cancelled")) problem = errorText(e);
    }
  }

  async function chooseFolder() {
    const picked = await open({ directory: true, defaultPath: outDir });
    if (picked) outDir = picked;
  }

  async function run() {
    if (!source || !("pages" in chosen)) return;
    busy = true;
    problem = "";
    written = [];
    progress = { done: 0, total: chosen.pages.length || total };
    try {
      written = await pdfToImages($state.snapshot(source), chosen.pages, dpi, format, outDir, stem(source.path), (p) => (progress = p));
    } catch (e) {
      problem = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="tool">
  <div class="work">
    {#if !source}
      <DropZone accept={["pdf"]} multiple={false} label={t("a PDF file")} onfiles={load} />
    {:else}
      <p><strong>{fileName(source.path)}</strong> <span class="soft">{count(total, "{n} page", "{n} pages")}</span>
        <button class="quiet" onclick={() => (source = null)} disabled={busy}>{t("Choose another")}</button></p>

      <fieldset class="row">
        <span class="soft">{t("Format")}</span>
        <label class="choice"><input type="radio" bind:group={format} value="Png" /> PNG <span class="soft">{t("sharp text")}</span></label>
        <label class="choice"><input type="radio" bind:group={format} value="Jpeg" /> JPEG <span class="soft">{t("smaller files")}</span></label>
      </fieldset>
      <fieldset class="row">
        <span class="soft">{t("Quality")}</span>
        <label class="choice"><input type="radio" bind:group={dpi} value={72} /> {t("Screen")}</label>
        <label class="choice"><input type="radio" bind:group={dpi} value={150} /> {t("Good")}</label>
        <label class="choice"><input type="radio" bind:group={dpi} value={300} /> {t("Print")}</label>
      </fieldset>
      <fieldset class="row">
        <span class="soft">{t("Pages")}</span>
        <label class="choice"><input type="radio" bind:group={which} value="all" /> {t("All")}</label>
        <label class="choice"><input type="radio" bind:group={which} value="some" /> {t("Only")}</label>
        <input type="text" bind:value={text} placeholder="1-3,5" aria-label={t("Pages to save")} disabled={which === "all"} />
        {#if "error" in chosen && text.trim()}<span class="error" role="status">{chosen.error}</span>{/if}
      </fieldset>

      <p class="row"><span class="soft">{t("Save in")}</span> <span class="path">{outDir}</span>
        <button onclick={chooseFolder} disabled={busy}>{t("Choose folder")}</button></p>

      {#if busy}
        <progress value={progress.done} max={progress.total} aria-label={t("Pages saved")}></progress>
        <p class="soft" role="status">{t("Page {done} of {total}", { done: progress.done, total: progress.total })}</p>
      {/if}
      {#if written.length}
        <p class="ok">{t("Saved {images}, starting with {name}", { images: count(written.length, "{n} image", "{n} images"), name: fileName(written[0]) })}</p>
      {/if}
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  {#if source}
    <div class="actions row">
      {#if written.length}<button onclick={() => revealItemInDir(written[0])}>{t("Show in folder")}</button>{/if}
      <span class="grow"></span>
      <button class="primary" onclick={run} disabled={busy || !("pages" in chosen)}>{busy ? t("Saving…") : t("Save images")}</button>
    </div>
  {/if}
</section>

<style>
  .work { display: grid; gap: 14px; align-content: start; }
  input[type="text"] { width: 160px; }
  progress { width: min(420px, 100%); accent-color: var(--blue); }
  .path { overflow-wrap: anywhere; }
</style>
