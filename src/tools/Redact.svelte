<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    errorText, extension, fileName, folderOf, IMAGE_EXTENSIONS, imageThumb, isAppError, joinPath, pdfInfo, redactFind, redactFindImage, redactImage, redactPdf,
    renderThumb, stem, withPassword,
    type PageInfo, type Placement, type RedactKind, type Source,
  } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { clampZoom, MAX_ZOOM, MIN_ZOOM, pinch } from "../lib/zoom";
  import { count, m, t } from "../lib/i18n.svelte";

  /** `found` marks areas the search added, so searching again replaces them. */
  type Area = Placement & { id: number; found: boolean };

  let source = $state<Source | null>(null);
  /** A picture file instead of a PDF: it has one "page". */
  const picture = $derived(!!source && IMAGE_EXTENSIONS.includes(extension(source.path)));
  let info = $state<PageInfo[]>([]);
  let page = $state(0);
  let pageUrl = $state("");
  let sheet = $state<HTMLDivElement>();

  let areas = $state<Area[]>([]);
  let nextId = 0;

  const kinds: { id: RedactKind; label: string }[] = [
    { id: "Bank", label: m("Bank account numbers (IBAN, RIB)") },
    { id: "Card", label: m("Card numbers") },
    { id: "SocialSecurity", label: m("French social security numbers") },
    { id: "Email", label: m("Email addresses") },
    { id: "Phone", label: m("Phone numbers") },
    { id: "Name", label: m("Names after a title or label (Mr, Mme, Name:)") },
    { id: "Address", label: m("Street addresses and postcodes") },
    { id: "Document", label: m("Identity document numbers") },
    { id: "Date", label: m("Dates, such as a date of birth") },
  ];
  let wanted = $state<RedactKind[]>(["Bank", "Card", "SocialSecurity", "Name", "Address", "Document"]);
  let words = $state("");
  let searching = $state(false);
  let searched = $state<number | null>(null);

  let busy = $state(false);
  let problem = $state("");
  let saved = $state("");

  const onThisPage = $derived(areas.filter((a) => a.page === page));
  /** [page, how many areas], for pages that have some. */
  const perPage = $derived(
    [...areas.reduce((seen, a) => seen.set(a.page, (seen.get(a.page) ?? 0) + 1), new Map<number, number>())].sort((a, b) => a[0] - b[0]),
  );
  const wordList = $derived(words.split("\n").map((w) => w.trim()).filter(Boolean));

  // How large the page is shown: 1 fills the column. Zoomed in, it is drawn finer.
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
        // Only its shape is needed here, to lay the page out before it is drawn.
        const { width, height } = await createImageBitmap(await imageThumb(path, 1000));
        info = [{ width, height, rotation: 0 }];
        // Start reading its text now, so the search is ready when it is asked for.
        redactFindImage(path, [], []).catch(() => {});
      } else {
        info = (await withPassword(next, pdfInfo)).pages;
      }
      source = next;
      page = 0;
      areas = [];
      searched = null;
    } catch (e) {
      if (!(isAppError(e) && e.kind === "Cancelled")) problem = errorText(e);
    }
  }

  async function search() {
    if (!source) return;
    searching = true;
    problem = "";
    try {
      const found = await (picture
        ? redactFindImage(source.path, $state.snapshot(wanted), wordList)
        : redactFind($state.snapshot(source), $state.snapshot(wanted), wordList));
      areas = [...areas.filter((a) => !a.found), ...found.map((a) => ({ ...a, id: nextId++, found: true }))];
      searched = found.length;
      if (found.length) page = Math.min(...found.map((a) => a.page));
    } catch (e) {
      problem = errorText(e);
    } finally {
      searching = false;
    }
  }

  // Drawing, moving and resizing with pointer events. The element that was pressed keeps
  // the pointer, and its moves bubble up to the page.
  type Grip = { area: Area; how: "draw" | "move" | "resize"; x: number; y: number; start: Placement };
  let grip: Grip | null = null;
  const within = (v: number, max: number) => Math.max(0, Math.min(max, v));

  function hold(area: Area, how: Grip["how"], e: PointerEvent) {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    grip = { area, how, x: e.clientX, y: e.clientY, start: { ...area } };
  }
  function begin(e: PointerEvent) {
    if (!sheet || e.button !== 0) return;
    const box = sheet.getBoundingClientRect();
    areas.push({ id: nextId++, found: false, page, x: (e.clientX - box.left) / box.width, y: (e.clientY - box.top) / box.height, w: 0, h: 0 });
    hold(areas[areas.length - 1], "draw", e);
  }
  function drag(e: PointerEvent) {
    if (!grip || !sheet) return;
    const box = sheet.getBoundingClientRect();
    const dx = (e.clientX - grip.x) / box.width;
    const dy = (e.clientY - grip.y) / box.height;
    const { area, start } = grip;
    if (grip.how === "move") {
      area.x = within(start.x + dx, 1 - area.w);
      area.y = within(start.y + dy, 1 - area.h);
    } else if (grip.how === "resize") {
      area.w = Math.max(0.01, within(start.w + dx, 1 - start.x));
      area.h = Math.max(0.005, within(start.h + dy, 1 - start.y));
    } else {
      // From where the press started to where the pointer is now, in either direction.
      const [toX, toY] = [within(start.x + dx, 1), within(start.y + dy, 1)];
      area.x = Math.min(start.x, toX);
      area.y = Math.min(start.y, toY);
      area.w = Math.abs(toX - start.x);
      area.h = Math.abs(toY - start.y);
    }
  }
  function release() {
    // A click without a drag leaves no box behind.
    if (grip?.how === "draw" && (grip.area.w < 0.005 || grip.area.h < 0.003)) areas = areas.filter((a) => a.id !== grip!.area.id);
    grip = null;
  }

  async function write() {
    if (!source) return;
    // Photos stay JPEG; anything else becomes a PNG, which loses nothing.
    const type = !picture ? "pdf" : ["jpg", "jpeg", "heic", "heif"].includes(extension(source.path)) ? "jpg" : "png";
    const out = await save({
      defaultPath: joinPath(folderOf(source.path), `${stem(source.path)}-redacted.${type}`),
      filters: [{ name: type.toUpperCase(), extensions: [type] }],
    });
    if (!out) return;
    busy = true;
    problem = saved = "";
    try {
      const boxes = areas.map(({ page, x, y, w, h }) => ({ page, x, y, w, h }));
      await (picture ? redactImage(source.path, boxes, out) : redactPdf($state.snapshot(source), boxes, out));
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
        <div class="pageside">
          <div class="zoomed">
          <div
            class="sheet"
            use:pinch={(factor) => (zoom = clampZoom(zoom * factor))}
            style:width="{zoom * 100}%"
            role="application"
            aria-label={t("Page, drag to hide an area")}
            bind:this={sheet}
            style:aspect-ratio="{info[page].width} / {info[page].height}"
            onpointerdown={begin}
            onpointermove={drag}
            onpointerup={release}
            onpointercancel={release}
          >
            {#if pageUrl}<img src={pageUrl} alt="{t('Page')} {page + 1}" draggable="false" />{/if}
            {#each onThisPage as area (area.id)}
              <div
                class="area"
                role="img"
                aria-label={t("Hidden area, drag to move")}
                style:left="{area.x * 100}%"
                style:top="{area.y * 100}%"
                style:width="{area.w * 100}%"
                style:height="{area.h * 100}%"
                onpointerdown={(e) => hold(area, "move", e)}
              >
                <button class="remove" aria-label={t("Remove this area")} onpointerdown={(e) => e.stopPropagation()} onclick={() => (areas = areas.filter((a) => a.id !== area.id))}>✕</button>
                <span class="corner" role="slider" tabindex="-1" aria-label={t("Resize")} aria-valuenow={Math.round(area.w * 100)} onpointerdown={(e) => hold(area, "resize", e)}></span>
              </div>
            {/each}
          </div>
          </div>
        </div>

        <aside>
          <h2>{t("Hide by hand")}</h2>
          <p class="soft">{t("Drag on the page to draw a box over what to hide.")}</p>

          <h2>{t("Find automatically")}</h2>
          <fieldset>
            {#each kinds as kind (kind.id)}
              <label class="choice"><input type="checkbox" value={kind.id} bind:group={wanted} /> {t(kind.label)}</label>
            {/each}
          </fieldset>
          <label class="words">
            {t("Words or names to hide, one per line")}
            <textarea rows="3" bind:value={words} spellcheck="false" autocomplete="off"></textarea>
          </label>
          <button onclick={search} disabled={searching || busy || (wanted.length === 0 && wordList.length === 0)}>
            {searching ? t("Searching…") : picture ? t("Find in this picture") : t("Find in the whole document")}
          </button>
          <p class="soft">{t("Scans and photos are read first. Names and addresses are found by how they are written, so check what was missed.")}</p>
          {#if searched !== null}
            <p class="soft" role="status">
              {searched
                ? count(searched, "{n} area found. Check each one before saving.", "{n} areas found. Check each one before saving.")
                : t("Nothing found. You can still hide by hand.")}
            </p>
          {/if}

          {#if perPage.length}
            <div class="row pages">
              {#each perPage as [index, howMany] (index)}
                <button class:here={index === page} onclick={() => (page = index)}>{t("Page {page}", { page: index + 1 })} · {howMany}</button>
              {/each}
              <button class="quiet" onclick={() => ((areas = []), (searched = null))}>{t("Remove all")}</button>
            </div>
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
          ? t("Saved as a new picture. Details stored inside a photo, such as where it was taken, are removed too.")
          : t("Pages with a hidden area are saved as pictures, so nothing is left underneath. Their text can no longer be selected.")}
      </span>
      <span class="grow"></span>
      {#if saved}
        <span class="ok">{t("Saved {name}", { name: fileName(saved) })}</span>
        <button onclick={() => revealItemInDir(saved)}>{t("Show in folder")}</button>
      {/if}
      {#if areas.length}<span class="soft">{count(areas.length, "{n} area to hide", "{n} areas to hide")}</span>{/if}
      <button class="primary" onclick={write} disabled={busy || areas.length === 0}>{busy ? t("Saving…") : picture ? t("Save redacted image") : t("Save redacted PDF")}</button>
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
    background: #fff;
    box-shadow: var(--lift);
    cursor: crosshair;
    touch-action: none;
  }
  .sheet > img { display: block; width: 100%; height: 100%; pointer-events: none; }
  /* See-through until saved, so what is about to be hidden can be checked. */
  .area {
    position: absolute;
    background: rgb(0 0 0 / 0.6);
    outline: 1.5px solid var(--blue);
    cursor: move;
    touch-action: none;
  }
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
  /* Stays in view while the page scrolls, and scrolls by itself in a short window. */
  aside { position: sticky; top: 0; max-height: calc(100vh - 250px); overflow-y: auto; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; align-content: start; background: var(--sheet); padding: 16px; border: 1px solid var(--line); border-radius: 8px; }
  aside h2 { font-size: 15px; }
  aside h2:not(:first-child) { margin-top: 8px; }
  aside p, aside label { font-size: 13px; }
  fieldset { display: grid; gap: 6px; }
  .words { display: grid; gap: 4px; }
  textarea {
    border: 1px solid var(--line);
    background: var(--sheet);
    color: inherit;
    font: inherit;
    border-radius: 6px;
    padding: 6px 10px;
    resize: vertical;
    -webkit-user-select: text;
    user-select: text;
  }
  .pages { gap: 6px; margin-top: 4px; }
  .pages button { padding: 3px 8px; font-size: 13px; }
  .pages .here { border-color: var(--blue); }
  .note { max-width: 60ch; font-size: 13px; }
</style>
