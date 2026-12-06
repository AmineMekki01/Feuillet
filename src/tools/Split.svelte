<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { errorText, fileName, folderOf, isAppError, pdfInfo, split, stem, withPassword, type Source } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { count, t } from "../lib/i18n.svelte";
  import { everyN, parseRanges } from "../lib/ranges";

  let source = $state<Source | null>(null);
  let total = $state(0);
  let mode = $state<"ranges" | "every" | "each">("ranges");
  let text = $state("");
  let n = $state(2);
  let outDir = $state("");
  let busy = $state(false);
  let problem = $state("");
  let written = $state<string[]>([]);

  const plan = $derived.by((): { parts: number[][] } | { error: string } => {
    if (mode === "ranges") return parseRanges(text, total);
    if (mode === "each") return { parts: everyN(1, total) };
    return Number.isInteger(n) && n >= 1 ? { parts: everyN(n, total) } : { error: t("Type a whole number, 1 or more") };
  });

  const label = (part: number[]) => (part.length === 1 ? `${part[0] + 1}` : `${part[0] + 1}-${part.at(-1)! + 1}`);
  const preview = $derived.by(() => {
    if (!("parts" in plan)) return "";
    const shown = plan.parts.slice(0, 6).map(label).join(", ");
    return t("{files}: pages {list}", { files: count(plan.parts.length, "{n} file", "{n} files"), list: shown + (plan.parts.length > 6 ? ", …" : "") });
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
    if (!source || !("parts" in plan)) return;
    busy = true;
    problem = "";
    written = [];
    try {
      written = await split($state.snapshot(source), plan.parts, outDir, stem(source.path));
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
        <button class="quiet" onclick={() => (source = null)}>{t("Choose another")}</button></p>

      <fieldset>
        <label class="choice"><input type="radio" bind:group={mode} value="ranges" /> {t("By page ranges")}</label>
        {#if mode === "ranges"}
          <div class="indent">
            <!-- svelte-ignore a11y_autofocus -->
            <input type="text" bind:value={text} placeholder="1-3,5,8-" aria-label={t("Page ranges")} autofocus />
            <p class="soft">{t("Each part between commas becomes one file. “8-” means page 8 to the end.")}</p>
          </div>
        {/if}
        <label class="choice"><input type="radio" bind:group={mode} value="every" /> {t("Every few pages")}</label>
        {#if mode === "every"}
          <div class="indent">
            <label>{t("A new file every")} <input type="number" min="1" max={total} bind:value={n} /> {t("pages")}</label>
          </div>
        {/if}
        <label class="choice"><input type="radio" bind:group={mode} value="each" /> {t("One file per page")}</label>
      </fieldset>

      {#if "error" in plan}
        {#if mode !== "ranges" || text.trim()}<p class="error" role="status">{plan.error}</p>{/if}
      {:else}
        <p role="status">{preview}</p>
      {/if}

      <p class="row"><span class="soft">{t("Save in")}</span> <span class="path">{outDir}</span>
        <button onclick={chooseFolder}>{t("Choose folder")}</button></p>

      {#if written.length}
        <p class="ok">{t("Saved {files}, starting with {name}", { files: count(written.length, "{n} file", "{n} files"), name: fileName(written[0]) })}</p>
      {/if}
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  {#if source}
    <div class="actions row">
      {#if written.length}<button onclick={() => revealItemInDir(written[0])}>{t("Show in folder")}</button>{/if}
      <span class="grow"></span>
      <button class="primary" onclick={run} disabled={busy || !("parts" in plan)}>{busy ? t("Splitting…") : t("Split PDF")}</button>
    </div>
  {/if}
</section>

<style>
  .work { display: grid; gap: 14px; align-content: start; }
  fieldset { display: grid; gap: 8px; }
  .indent { margin-left: 24px; display: grid; gap: 4px; }
  input[type="text"] { width: min(360px, 100%); }
  input[type="number"] { width: 72px; }
  .path { overflow-wrap: anywhere; -webkit-user-select: text; user-select: text; }
</style>
