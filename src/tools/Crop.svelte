<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    convertImageTo, errorText, extension, fileName, folderOf, IMAGE_EXTENSIONS, imageSize, imageThumb, isAppError, joinPath, pdfInfo,
    renderThumb, reshapePdf, stem, withPassword,
    type ImageSize, type PageInfo, type Paper, type Source,
  } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import SizeOptions from "../lib/SizeOptions.svelte";
  import { clampZoom, MAX_ZOOM, MIN_ZOOM, pinch } from "../lib/zoom";
  import { m, t } from "../lib/i18n.svelte";

  /** The part to keep, in fractions of the page from its top-left corner. */
  type Box = { x: number; y: number; w: number; h: number };
  const WHOLE: Box = { x: 0, y: 0, w: 1, h: 1 };
  /** No side of the kept part gets smaller than this share of the page. */
  const SMALLEST = 0.02;

  let source = $state<Source | null>(null);
  /** A picture file instead of a PDF: it has one "page". */
  const picture = $derived(!!source && IMAGE_EXTENSIONS.includes(extension(source.path)));
  let info = $state<PageInfo[]>([]);
  let page = $state(0);
  let pageUrl = $state("");
  let sheet = $state<HTMLDivElement>();

  let box = $state<Box>({ ...WHOLE });
  const cropped = $derived(box.x > 0.001 || box.y > 0.001 || box.w < 0.999 || box.h < 0.999);
  let onlyThisPage = $state(false);
  let paper = $state<Paper | "">("");
  let size = $state<ImageSize | null | "bad">(null);

  const papers: { id: Paper; label: string }[] = [
    { id: "A4", label: "A4" },
    { id: "A5", label: "A5" },
    { id: "A3", label: "A3" },
    { id: "Letter", label: m("US Letter") },
    { id: "Legal", label: m("US Legal") },
  ];
  const shapes: { label: string; ratio: number }[] = [
    { label: m("Square"), ratio: 1 },
    { label: "4:3", ratio: 4 / 3 },
    { label: "3:2", ratio: 3 / 2 },
    { label: "16:9", ratio: 16 / 9 },
  ];

  let busy = $state(false);
  let problem = $state("");
  let saved = $state("");

  // How large the page is shown: at 1 the whole page fits in the window, so all four
  // corners can be reached. Zoomed in, it is drawn finer.
  let zoom = $state(1);
  const sharp = $derived(zoom > 1.5 ? 2400 : 1000);

  // Draw the current page; drop the previous picture when the page or file changes.
  $effect(() => {
    if (!source) return;
    let made = "";
    let gone = false;
    (picture ? imageThumb(source.path, sharp) : renderThumb($state.snapshot(source), page, sharp)).then(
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
      if (IMAGE_EXTENSIONS.includes(extension(path))) {
        const [width, height] = await imageSize(path);
        info = [{ width, height, rotation: 0 }];
      } else {
        info = (await withPassword(next, pdfInfo)).pages;
      }
      source = next;
      page = 0;
      box = { ...WHOLE };
      onlyThisPage = false;
    } catch (e) {
      if (!(isAppError(e) && e.kind === "Cancelled")) problem = errorText(e);
    }
  }

  /** The largest part of the page with this width-to-height shape, in the middle. */
  function shape(ratio: number) {
    // A wide picture gets the wide version of the shape, a tall one the tall version.
    const { width, height } = info[page];
    const wanted = (width >= height ? ratio : 1 / ratio) / (width / height);
    const [w, h] = wanted >= 1 ? [1, 1 / wanted] : [wanted, 1];
    box = { x: (1 - w) / 2, y: (1 - h) / 2, w, h };
  }

  // Dragging with pointer events. The element that was pressed keeps the pointer, and
  // its moves bubble up to the page.
  type Sides = { left?: boolean; top?: boolean; right?: boolean; bottom?: boolean };
  type Grip = { how: "draw" | "move" | Sides; x: number; y: number; start: Box; before: Box };
  let grip: Grip | null = null;
  const within = (v: number, min: number, max: number) => Math.max(min, Math.min(max, v));

  function hold(how: Grip["how"], e: PointerEvent, start: Box = { ...box }) {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    grip = { how, x: e.clientX, y: e.clientY, start, before: { ...box } };
  }
  // While the whole page is kept there is nothing to move, so a press anywhere draws.
  function begin(e: PointerEvent) {
    if (!sheet || e.button !== 0) return;
    const rect = sheet.getBoundingClientRect();
    hold("draw", e, { x: (e.clientX - rect.left) / rect.width, y: (e.clientY - rect.top) / rect.height, w: 0, h: 0 });
  }
  function drag(e: PointerEvent) {
    if (!grip || !sheet) return;
    const rect = sheet.getBoundingClientRect();
    const dx = (e.clientX - grip.x) / rect.width;
    const dy = (e.clientY - grip.y) / rect.height;
    const { how, start } = grip;
    if (how === "move") {
      box.x = within(start.x + dx, 0, 1 - start.w);
      box.y = within(start.y + dy, 0, 1 - start.h);
    } else if (how === "draw") {
      // From where the press started to where the pointer is now, in either direction.
      const [toX, toY] = [within(start.x + dx, 0, 1), within(start.y + dy, 0, 1)];
      if (Math.abs(toX - start.x) < SMALLEST || Math.abs(toY - start.y) < SMALLEST) return;
      box = { x: Math.min(start.x, toX), y: Math.min(start.y, toY), w: Math.abs(toX - start.x), h: Math.abs(toY - start.y) };
    } else {
      let [left, top, right, bottom] = [start.x, start.y, start.x + start.w, start.y + start.h];
      if (how.left) left = within(left + dx, 0, right - SMALLEST);
      if (how.right) right = within(right + dx, left + SMALLEST, 1);
      if (how.top) top = within(top + dy, 0, bottom - SMALLEST);
      if (how.bottom) bottom = within(bottom + dy, top + SMALLEST, 1);
      box = { x: left, y: top, w: right - left, h: bottom - top };
    }
  }

  const corners: { name: string; sides: Sides }[] = [
    { name: "top-left", sides: { left: true, top: true } },
    { name: "top-right", sides: { right: true, top: true } },
    { name: "bottom-left", sides: { left: true, bottom: true } },
    { name: "bottom-right", sides: { right: true, bottom: true } },
  ];

  const canSave = $derived(picture ? size !== "bad" && (cropped || size !== null) : cropped || paper !== "");

  async function write() {
    if (!source) return;
    // Photos stay JPEG; anything else becomes a PNG, which loses nothing.
    const type = !picture ? "pdf" : ["jpg", "jpeg", "heic", "heif"].includes(extension(source.path)) ? "jpg" : "png";
    const out = await save({
      defaultPath: joinPath(folderOf(source.path), `${stem(source.path)}-${cropped ? "cropped" : "resized"}.${type}`),
      filters: [{ name: type.toUpperCase(), extensions: [type] }],
    });
    if (!out) return;
    busy = true;
    problem = saved = "";
    const area = cropped ? ([box.x, box.y, box.w, box.h] as [number, number, number, number]) : null;
    try {
      if (picture) {
        const format = type === "jpg" ? "Jpeg" : "Png";
        await convertImageTo(source.path, { format, quality: 92, crop: area, size: size === "bad" ? null : $state.snapshot(size), max_bytes: null }, out);
      } else {
        const only = area && onlyThisPage ? page : null;
        await reshapePdf($state.snapshot(source), { area, only_page: only, paper: paper || null }, out);
      }
      saved = out;
    } catch (e) {
      problem = errorText(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="tool">
  {#if source}
    <div class="toolbar row">
      {#if !picture}
        <button class="square" onclick={() => page--} disabled={page === 0} aria-label={t("Previous page")}>‹</button>
        <span>{t("Page {done} of {total}", { done: page + 1, total: info.length })}</span>
        <button class="square" onclick={() => page++} disabled={page >= info.length - 1} aria-label={t("Next page")}>›</button>
      {/if}
      <span class="soft name">{fileName(source.path)}</span>
      <button class="quiet" onclick={() => (source = null)} disabled={busy}>{t("Choose another")}</button>
      <span class="grow"></span>
      <button class="square" onclick={() => (zoom = clampZoom(zoom / 1.25))} disabled={zoom <= MIN_ZOOM} aria-label={t("Zoom out")}>−</button>
      <button class="quiet percent" onclick={() => (zoom = 1)} title={t("Back to full page width")}>{Math.round(zoom * 100)}%</button>
      <button class="square" onclick={() => (zoom = clampZoom(zoom * 1.25))} disabled={zoom >= MAX_ZOOM} aria-label={t("Zoom in")}>+</button>
    </div>
  {/if}
  <div class="work">
    {#if !source}
      <DropZone accept={["pdf", ...IMAGE_EXTENSIONS]} multiple={false} label={t("a PDF or an image")} onfiles={load} />
    {:else}
      <div class="columns">
        <div class="zoomed">
          <div
            class="sheet"
            use:pinch={(factor) => (zoom = clampZoom(zoom * factor))}
            style:width="calc(min(100%, (100vh - 300px) * {info[page].width / info[page].height}) * {zoom})"
            role="application"
            aria-label={t("Page, drag to choose the part to keep")}
            bind:this={sheet}
            style:aspect-ratio="{info[page].width} / {info[page].height}"
            onpointerdown={begin}
            onpointermove={drag}
            onpointerup={() => (grip = null)}
            onpointercancel={() => (grip = null)}
          >
            {#if pageUrl}<img src={pageUrl} alt="{t('Page')} {page + 1}" draggable="false" />{/if}
            <div
              class="keep"
              role="img"
              aria-label={t("The part that is kept, drag to move")}
              style:left="{box.x * 100}%"
              style:top="{box.y * 100}%"
              style:width="{box.w * 100}%"
              style:height="{box.h * 100}%"
              onpointerdown={(e) => (cropped ? hold("move", e) : begin(e))}
            >
              {#each corners as corner (corner.name)}
                <span class="corner {corner.name}" role="slider" tabindex="-1" aria-label={t("Resize")} aria-valuenow={Math.round(box.w * 100)} onpointerdown={(e) => hold(corner.sides, e)}></span>
              {/each}
            </div>
          </div>
        </div>

        <aside>
          <h2>{t("Crop")}</h2>
          <p class="soft">{t("Pull the corners, or drag on the page to draw the part to keep.")}</p>
          {#if picture}
            <div class="row shapes">
              {#each shapes as s (s.label)}
                <button onclick={() => shape(s.ratio)}>{t(s.label)}</button>
              {/each}
            </div>
            <p class="soft" role="status">
              {t("Kept part: {w} × {h} pixels", { w: Math.round(box.w * info[0].width), h: Math.round(box.h * info[0].height) })}
            </p>
          {:else if cropped && info.length > 1}
            <fieldset>
              <label class="choice"><input type="radio" bind:group={onlyThisPage} value={false} /> {t("Crop every page the same way")}</label>
              <label class="choice"><input type="radio" bind:group={onlyThisPage} value={true} /> {t("Crop this page only")}</label>
            </fieldset>
          {/if}
          <button onclick={() => (box = { ...WHOLE })} disabled={!cropped}>{picture ? t("Keep the whole picture") : t("Keep the whole page")}</button>

          <h2>{picture ? t("Resize") : t("Page size")}</h2>
          {#if picture}
            <div class="row"><SizeOptions bind:value={size} /></div>
          {:else}
            <select bind:value={paper} aria-label={t("Page size")}>
              <option value="">{t("Keep as it is")}</option>
              {#each papers as p (p.id)}<option value={p.id}>{t(p.label)}</option>{/each}
            </select>
            {#if paper}<p class="soft">{t("Every page is scaled to fit the paper and centred, upright or sideways as it is now.")}</p>{/if}
          {/if}
        </aside>
      </div>
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  {#if source}
    <div class="actions row">
      <span class="soft note">
        {picture
          ? t("Saved as a new picture. The original is kept.")
          : t("Saved as a new PDF. What is cropped away is hidden, not deleted: use Redact for anything that must be gone.")}
      </span>
      <span class="grow"></span>
      {#if saved}
        <span class="ok">{t("Saved {name}", { name: fileName(saved) })}</span>
        <button onclick={() => revealItemInDir(saved)}>{t("Show in folder")}</button>
      {/if}
      <button class="primary" onclick={write} disabled={busy || !canSave}>{busy ? t("Saving…") : picture ? t("Save image") : t("Save PDF")}</button>
    </div>
  {/if}
</section>

<style>
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) 300px; gap: 20px; align-items: start; }
  .toolbar { gap: 4px; padding: 8px 28px; margin-top: 14px; background: var(--sheet); border-block: 1px solid var(--line); }
  .toolbar .name { margin-left: 8px; }
  .square { width: 34px; padding: 0; }
  .percent { min-width: 56px; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 30ch; }
  /* The page at the full width of its column, keeping its shape; the work area scrolls. */
  .zoomed { overflow-x: auto; padding: 4px; }
  .sheet {
    position: relative;
    overflow: hidden;
    background: #fff;
    box-shadow: var(--lift);
    cursor: crosshair;
    touch-action: none;
  }
  .sheet > img { display: block; width: 100%; height: 100%; pointer-events: none; }
  /* Everything outside the kept part is dimmed by one very wide shadow. */
  .keep {
    position: absolute;
    box-shadow: 0 0 0 9999px rgb(0 0 0 / 0.5);
    outline: 1.5px solid var(--blue);
    outline-offset: -1.5px;
    cursor: move;
    touch-action: none;
  }
  .corner {
    position: absolute;
    width: 16px;
    height: 16px;
    background: var(--blue);
    border: 2px solid #fff;
    border-radius: 3px;
    touch-action: none;
  }
  .top-left { left: 0; top: 0; cursor: nwse-resize; }
  .top-right { right: 0; top: 0; cursor: nesw-resize; }
  .bottom-left { left: 0; bottom: 0; cursor: nesw-resize; }
  .bottom-right { right: 0; bottom: 0; cursor: nwse-resize; }
  /* Stays in view while the page scrolls, and scrolls by itself in a short window. */
  aside { position: sticky; top: 0; max-height: calc(100vh - 250px); overflow-y: auto; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; align-content: start; background: var(--sheet); padding: 16px; border: 1px solid var(--line); border-radius: 8px; }
  aside h2 { font-size: 15px; }
  aside h2:not(:first-child) { margin-top: 8px; }
  aside p, aside label { font-size: 13px; }
  fieldset { display: grid; gap: 6px; }
  .shapes { gap: 6px; }
  .shapes button { padding: 3px 10px; font-size: 13px; }
  .note { max-width: 60ch; font-size: 13px; }
</style>
