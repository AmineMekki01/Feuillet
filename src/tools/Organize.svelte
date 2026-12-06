<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    assemble, errorText, fileName, folderOf, isAppError, joinPath, pdfInfo, renderThumb, stem, withPassword,
    type Source,
  } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { count, t } from "../lib/i18n.svelte";
  import { rotateSelected, type GridPage } from "../lib/grid";
  import PageGrid from "../lib/PageGrid.svelte";
  import Thumb from "../lib/Thumb.svelte";

  let sources = $state<Source[]>([]);
  let pages = $state<GridPage[]>([]);
  let busy = $state(false);
  let problems = $state<string[]>([]);
  let saved = $state("");
  let nextId = 0;

  const selected = $derived(pages.filter((p) => p.selected));
  const fileCount = $derived(new Set(pages.map((p) => p.source)).size);

  async function add(paths: string[]) {
    problems = [];
    for (const path of paths) {
      const source: Source = { path };
      try {
        const info = await withPassword(source, pdfInfo);
        const index = sources.push(source) - 1;
        pages.push(...info.pages.map((p, page) => ({ id: nextId++, source: index, page, rotate: 0, info: p, selected: false })));
      } catch (e) {
        if (!(isAppError(e) && e.kind === "Cancelled")) problems.push(errorText(e));
      }
    }
  }

  async function write(which: GridPage[]) {
    const first = sources[which[0].source].path;
    const out = await save({
      defaultPath: joinPath(folderOf(first), `${stem(first)}-organized.pdf`),
      filters: [{ name: "PDF", extensions: ["pdf"] }],
    });
    if (!out) return;
    busy = true;
    problems = [];
    saved = "";
    try {
      await assemble($state.snapshot(sources), which.map(({ source, page, rotate }) => ({ source, page, rotate })), out);
      saved = out;
    } catch (e) {
      problems = [
        isAppError(e) && e.kind === "OutputIsInput"
          ? t("Choose a different name: this would overwrite one of the files you opened.")
          : errorText(e),
      ];
    } finally {
      busy = false;
    }
  }
</script>

<section class="tool">
  <div class="work">
    {#if pages.length === 0}
      <DropZone accept={["pdf"]} label={t("PDF files")} onfiles={add} />
    {:else}
      <div class="row bar">
        <button onclick={() => (pages = rotateSelected(pages, -90))} disabled={!selected.length}>{t("Rotate left")}</button>
        <button onclick={() => (pages = rotateSelected(pages, 90))} disabled={!selected.length}>{t("Rotate right")}</button>
        <button onclick={() => (pages = pages.filter((p) => !p.selected))} disabled={!selected.length}>{t("Delete")}</button>
        <button onclick={() => (pages = pages.map((p) => ({ ...p, selected: true })))}>{t("Select all")}</button>
        <button class="quiet" onclick={() => ((pages = []), (sources = []), (saved = ""))}>{t("Clear")}</button>
        <span class="grow"></span>
        <span class="soft">
          {t("{pages} from {files}", { pages: count(pages.length, "{n} page", "{n} pages"), files: count(fileCount, "{n} file", "{n} files") })}{selected.length ? t(", {n} selected", { n: selected.length }) : ""}
        </span>
      </div>
      <PageGrid bind:items={pages}>
        {#snippet tile(item: GridPage)}
          <Thumb load={(w) => renderThumb(sources[item.source], item.page, w)} width={140} rotate={item.rotate} />
        {/snippet}
      </PageGrid>
      <p class="soft hint">{t("Drag to reorder. R rotates, Delete removes, Shift-click selects a range.")}</p>
      <DropZone accept={["pdf"]} label={t("PDF files")} compact onfiles={add} />
    {/if}
    {#each problems as problem}<p class="error" role="alert">{problem}</p>{/each}
  </div>

  {#if pages.length}
    <div class="actions row">
      {#if saved}
        <span class="ok">{t("Saved {name}", { name: fileName(saved) })}</span>
        <button onclick={() => revealItemInDir(saved)}>{t("Show in folder")}</button>
      {/if}
      <span class="grow"></span>
      {#if selected.length}
        <button onclick={() => write(selected)} disabled={busy}>{t("Save selected pages")}</button>
      {/if}
      <button class="primary" onclick={() => write(pages)} disabled={busy}>{busy ? t("Saving…") : t("Save PDF")}</button>
    </div>
  {/if}
</section>

<style>
  .bar { margin-bottom: 14px; }
  .hint { margin: 14px 0; }
</style>
