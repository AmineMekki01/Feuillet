<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { errorText, fileName, folderOf, IMAGE_EXTENSIONS, imagesToPdf, imageThumb, joinPath, stem, type PageSize } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { count, t } from "../lib/i18n.svelte";
  import PageGrid from "../lib/PageGrid.svelte";
  import Thumb from "../lib/Thumb.svelte";

  type Item = { id: number; path: string; selected: boolean; rotate: number; source: number };

  let items = $state<Item[]>([]);
  let size = $state<PageSize>("A4");
  let busy = $state(false);
  let problem = $state("");
  let saved = $state("");
  let nextId = 0;

  const selected = $derived(items.filter((i) => i.selected));

  function add(paths: string[]) {
    items.push(...paths.map((path) => ({ id: nextId++, path, selected: false, rotate: 0, source: 0 })));
  }

  async function write() {
    const first = items[0].path;
    const out = await save({
      defaultPath: joinPath(folderOf(first), `${stem(first)}.pdf`),
      filters: [{ name: "PDF", extensions: ["pdf"] }],
    });
    if (!out) return;
    busy = true;
    problem = "";
    saved = "";
    try {
      await imagesToPdf(items.map((i) => i.path), size, out);
      saved = out;
    } catch (e) {
      problem = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="tool">
  <div class="work">
    {#if items.length === 0}
      <DropZone accept={IMAGE_EXTENSIONS} label={t("images")} onfiles={add} />
    {:else}
      <div class="row bar">
        <button onclick={() => (items = items.filter((i) => !i.selected))} disabled={!selected.length}>{t("Remove")}</button>
        <button class="quiet" onclick={() => ((items = []), (saved = ""))}>{t("Clear")}</button>
        <span class="grow"></span>
        <span class="soft">{t("{images}, one page each", { images: count(items.length, "{n} image", "{n} images") })}</span>
      </div>
      <PageGrid bind:items rotatable={false}>
        {#snippet tile(item: Item)}
          <Thumb load={(w) => imageThumb(item.path, w)} width={140} />
        {/snippet}
      </PageGrid>
      <p class="soft hint">{t("Drag to set the page order. Delete removes the selected images.")}</p>
      <DropZone accept={IMAGE_EXTENSIONS} label={t("images")} compact onfiles={add} />
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  {#if items.length}
    <div class="actions row">
      <fieldset class="row">
        <span class="soft">{t("Page size")}</span>
        <label class="choice"><input type="radio" bind:group={size} value="A4" /> A4</label>
        <label class="choice"><input type="radio" bind:group={size} value="Letter" /> Letter</label>
        <label class="choice"><input type="radio" bind:group={size} value="Fit" /> {t("Same as each image")}</label>
      </fieldset>
      <span class="grow"></span>
      {#if saved}
        <span class="ok">{t("Saved {name}", { name: fileName(saved) })}</span>
        <button onclick={() => revealItemInDir(saved)}>{t("Show in folder")}</button>
      {/if}
      <button class="primary" onclick={write} disabled={busy}>{busy ? t("Saving…") : t("Save PDF")}</button>
    </div>
  {/if}
</section>

<style>
  .bar { margin-bottom: 14px; }
  .hint { margin: 14px 0; }
</style>
