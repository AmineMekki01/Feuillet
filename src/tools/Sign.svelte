<script lang="ts">
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    errorText, fileName, folderOf, IMAGE_EXTENSIONS, isAppError, joinPath, pdfInfo, renderThumb, signatureFromImage, signPdf,
    stem, withPassword,
    type PageInfo, type Placement, type Source,
  } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { count, t } from "../lib/i18n.svelte";
  import SignaturePad from "../lib/SignaturePad.svelte";

  const STORED = "feuillet.signature";
  type Placed = Placement & { id: number };

  let source = $state<Source | null>(null);
  let info = $state<PageInfo[]>([]);
  let page = $state(0);
  let pageUrl = $state("");
  let sheet = $state<HTMLDivElement>();

  // The signature is a PNG data URL, remembered on this computer between uses.
  let signature = $state(localStorage.getItem(STORED) ?? "");
  let ratio = $state(3); // width / height of the signature picture
  let placed = $state<Placed[]>([]);
  let nextId = 0;

  let busy = $state(false);
  let problem = $state("");
  let saved = $state("");

  const onThisPage = $derived(placed.filter((p) => p.page === page));

  $effect(() => {
    if (!signature) return;
    const picture = new Image();
    picture.onload = () => (ratio = picture.naturalWidth / picture.naturalHeight);
    picture.src = signature;
  });

  // Draw the current page; drop the previous picture when the page or file changes.
  $effect(() => {
    if (!source) return;
    let made = "";
    let gone = false;
    renderThumb($state.snapshot(source), page, 1000).then(
      (blob) => {
        if (!gone) pageUrl = made = URL.createObjectURL(blob);
      },
      (e) => (problem = errorText(e)),
    );
    return () => {
      gone = true;
      if (made) URL.revokeObjectURL(made);
    };
  });

  async function load([path]: string[]) {
    const next: Source = { path };
    problem = saved = "";
    try {
      info = (await withPassword(next, pdfInfo)).pages;
      source = next;
      page = 0;
      placed = [];
    } catch (e) {
      if (!(isAppError(e) && e.kind === "Cancelled")) problem = errorText(e);
    }
  }

  function keep(png: string) {
    signature = png;
    localStorage.setItem(STORED, png);
  }
  function forget() {
    signature = "";
    placed = [];
    localStorage.removeItem(STORED);
  }

  async function importPicture() {
    const path = await open({ filters: [{ name: t("images"), extensions: IMAGE_EXTENSIONS }] });
    if (!path) return;
    problem = "";
    try {
      const blob = await signatureFromImage(path);
      keep(
        await new Promise<string>((resolve, reject) => {
          const reader = new FileReader();
          reader.onload = () => resolve(reader.result as string);
          reader.onerror = () => reject(reader.error);
          reader.readAsDataURL(blob);
        }),
      );
    } catch (e) {
      problem = errorText(e);
    }
  }

  /** A new copy of the signature, a third of the page wide, in the lower right. */
  function add() {
    const { width, height } = info[page];
    const w = 0.32;
    const h = Math.min(0.4, (w * width) / (ratio * height));
    placed.push({ id: nextId++, page, x: 0.6, y: 0.78, w, h });
  }

  // Moving and resizing with pointer events (HTML drag and drop does not work in the
  // window on Windows while file drop is on).
  let grip: { item: Placed; resize: boolean; x: number; y: number; start: Placement } | null = null;
  function hold(item: Placed, resize: boolean, e: PointerEvent) {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    grip = { item, resize, x: e.clientX, y: e.clientY, start: { ...item } };
  }
  function drag(e: PointerEvent) {
    if (!grip || !sheet) return;
    const box = sheet.getBoundingClientRect();
    const dx = (e.clientX - grip.x) / box.width;
    const dy = (e.clientY - grip.y) / box.height;
    const { item, start } = grip;
    if (grip.resize) {
      // Keep the signature's shape: height follows width.
      const w = Math.max(0.05, Math.min(1 - start.x, start.w + dx));
      item.w = w;
      item.h = (start.h * w) / start.w;
    } else {
      item.x = Math.max(0, Math.min(1 - item.w, start.x + dx));
      item.y = Math.max(0, Math.min(1 - item.h, start.y + dy));
    }
  }

  async function write() {
    if (!source) return;
    const out = await save({
      defaultPath: joinPath(folderOf(source.path), `${stem(source.path)}-signed.pdf`),
      filters: [{ name: "PDF", extensions: ["pdf"] }],
    });
    if (!out) return;
    busy = true;
    problem = saved = "";
    try {
      const png = new Uint8Array(await (await fetch(signature)).arrayBuffer());
      await signPdf($state.snapshot(source), png, placed.map(({ page, x, y, w, h }) => ({ page, x, y, w, h })), out);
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
    {#if !source}
      <DropZone accept={["pdf"]} multiple={false} label={t("a PDF file")} onfiles={load} />
    {:else}
      <div class="columns">
        <div class="pageside">
          <div class="row nav">
            <button onclick={() => page--} disabled={page === 0} aria-label={t("Previous page")}>‹</button>
            <span>{t("Page {done} of {total}", { done: page + 1, total: info.length })}</span>
            <button onclick={() => page++} disabled={page >= info.length - 1} aria-label={t("Next page")}>›</button>
            <span class="grow"></span>
            <strong class="name">{fileName(source.path)}</strong>
            <button class="quiet" onclick={() => (source = null)} disabled={busy}>{t("Choose another")}</button>
          </div>
          <div class="sheet" bind:this={sheet} style:aspect-ratio="{info[page].width} / {info[page].height}">
            {#if pageUrl}<img src={pageUrl} alt="{t('Page')} {page + 1}" draggable="false" />{/if}
            {#each onThisPage as item (item.id)}
              <div
                class="placed"
                role="img"
                aria-label={t("Signature, drag to move")}
                style:left="{item.x * 100}%"
                style:top="{item.y * 100}%"
                style:width="{item.w * 100}%"
                style:height="{item.h * 100}%"
                onpointerdown={(e) => hold(item, false, e)}
                onpointermove={drag}
                onpointerup={() => (grip = null)}
                onpointercancel={() => (grip = null)}
              >
                <img src={signature} alt="" draggable="false" />
                <button class="remove" aria-label={t("Remove this signature")} onpointerdown={(e) => e.stopPropagation()} onclick={() => (placed = placed.filter((p) => p !== item))}>✕</button>
                <span
                  class="corner"
                  role="slider"
                  tabindex="-1"
                  aria-label={t("Resize")}
                  aria-valuenow={Math.round(item.w * 100)}
                  onpointerdown={(e) => hold(item, true, e)}
                  onpointermove={drag}
                  onpointerup={() => (grip = null)}
                  onpointercancel={() => (grip = null)}
                ></span>
              </div>
            {/each}
          </div>
        </div>

        <aside>
          <h2>{t("Your signature")}</h2>
          {#if signature}
            <div class="preview"><img src={signature} alt={t("Your signature")} /></div>
            <button class="primary" onclick={add}>{t("Add to this page")}</button>
            <p class="soft">{t("Drag the signature where it belongs. Pull its corner to resize.")}</p>
            <p class="soft">
              {t("Your signature is kept on this computer for next time.")}
              <button class="quiet link" onclick={forget}>{t("Forget it")}</button>
            </p>
            <button onclick={() => (signature = "")}>{t("Change signature")}</button>
          {:else}
            <SignaturePad onready={keep} />
            <button onclick={importPicture}>{t("Import a picture…")}</button>
            <p class="soft">{t("A photo of your signature on white paper works: the paper is removed.")}</p>
          {/if}
        </aside>
      </div>
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  {#if source}
    <div class="actions row">
      <span class="soft">{t("This adds a picture of your signature. It is not a certified digital signature.")}</span>
      <span class="grow"></span>
      {#if saved}
        <span class="ok">{t("Saved {name}", { name: fileName(saved) })}</span>
        <button onclick={() => revealItemInDir(saved)}>{t("Show in folder")}</button>
      {/if}
      {#if placed.length}<span class="soft">{count(placed.length, "{n} signature placed", "{n} signatures placed")}</span>{/if}
      <button class="primary" onclick={write} disabled={busy || placed.length === 0}>{busy ? t("Saving…") : t("Save signed PDF")}</button>
    </div>
  {/if}
</section>

<style>
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 20px; align-items: start; }
  .nav { margin-bottom: 10px; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 30ch; }
  /* The page, as tall as the window allows, keeping its shape. */
  .sheet {
    position: relative;
    max-height: calc(100vh - 210px);
    max-width: 100%;
    margin: 0 auto;
    background: #fff;
    box-shadow: var(--lift);
  }
  .sheet > img { display: block; width: 100%; height: 100%; }
  .placed {
    position: absolute;
    outline: 1.5px dashed var(--blue);
    cursor: move;
    touch-action: none;
  }
  .placed img { width: 100%; height: 100%; display: block; pointer-events: none; }
  .remove {
    position: absolute;
    top: -12px;
    right: -12px;
    width: 22px;
    height: 22px;
    padding: 0;
    border-radius: 50%;
    font-size: 11px;
    line-height: 1;
  }
  .corner {
    position: absolute;
    right: -7px;
    bottom: -7px;
    width: 14px;
    height: 14px;
    background: var(--blue);
    border: 2px solid #fff;
    border-radius: 3px;
    cursor: nwse-resize;
    touch-action: none;
  }
  aside { display: grid; gap: 12px; align-content: start; background: var(--sheet); padding: 16px; border-radius: 2px; box-shadow: var(--lift); }
  aside h2 { font-size: 15px; }
  aside p { font-size: 13px; }
  .preview { background: #fff; border: 1px solid var(--line); border-radius: 6px; padding: 10px; display: grid; place-items: center; min-height: 80px; }
  .preview img { max-width: 100%; max-height: 110px; }
  .link { padding: 0 2px; text-decoration: underline; font-size: inherit; }
</style>
