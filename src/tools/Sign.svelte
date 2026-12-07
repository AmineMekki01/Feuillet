<script lang="ts">
  import { open, save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    errorText, fileName, findSignatureSpots, folderOf, IMAGE_EXTENSIONS, isAppError, joinPath, pdfInfo, renderThumb, signatureFromImage, signPdf,
    stem, withPassword,
    type Mark, type PageInfo, type Placement, type Source,
  } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { clampZoom, MAX_ZOOM, MIN_ZOOM, pinch } from "../lib/zoom";
  import { count, language, m, t } from "../lib/i18n.svelte";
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

  // What is typed on the pages. Here `x`, `y` are the top-left corner of each item.
  type Written = Mark & { id: number };
  let written = $state<Written[]>([]);
  /** What a click on the page adds: a kind of mark, or one of the user's details by its id. */
  let adding = $state("text");

  // The user's own details, typed once and kept on this computer, to place with a click.
  const DETAILS = "feuillet.details";
  const fields = [
    { id: "name", label: m("Name") },
    { id: "address", label: m("Address") },
    { id: "email", label: m("Email") },
    { id: "phone", label: m("Phone") },
  ];
  let details = $state<Record<string, string>>(JSON.parse(localStorage.getItem(DETAILS) ?? "{}"));
  $effect(() => localStorage.setItem(DETAILS, JSON.stringify(details)));
  const known = $derived(fields.filter((f) => details[f.id]?.trim()));
  let size = $state(12);
  let active = $state(-1);
  let sheetWidth = $state(0);
  let probe = $state<HTMLSpanElement>();
  const writtenHere = $derived(written.filter((w) => w.page === page));
  /** Screen pixels per point of the page. */
  const scale = $derived(info[page] ? sheetWidth / info[page].width : 1);
  const filled = $derived(written.filter((w) => w.kind !== "Text" || w.text.trim()));

  /** How far below the top of a text box its first line of letters sits, in letter sizes. */
  function baseline(): number {
    if (!probe) return 0.95;
    const box = probe.getBoundingClientRect();
    return (probe.firstElementChild!.getBoundingClientRect().bottom - box.top) / parseFloat(getComputedStyle(probe).fontSize);
  }

  function write(e: PointerEvent) {
    // Only clicks on the page itself, not on something already placed on it.
    if (!sheet || e.target !== sheet || e.button !== 0) return;
    const box = sheet.getBoundingClientRect();
    const [x, y] = [(e.clientX - box.left) / box.width, (e.clientY - box.top) / box.height];
    const kind = adding === "check" ? "Check" : adding === "cross" ? "Cross" : "Text";
    // Text starts at the click and sits on it; a tick or cross is centred on it.
    const [left, up] = kind === "Text" ? [0, baseline() * size] : [size / 2, size / 2];
    const text =
      adding === "date" ? new Date().toLocaleDateString(language.current === "fr" ? "fr-FR" : "en-GB") : (details[adding]?.trim() ?? "");
    written.push({ id: nextId++, page, kind, x: x - (left * scale) / box.width, y: y - (up * scale) / box.height, size, text });
    active = written[written.length - 1].id;
    // Ticks are often put in several boxes in a row; anything else is placed once.
    if (kind === "Text") adding = "text";
    // The press would otherwise take the focus away from the text just made.
    e.preventDefault();
  }
  function focusNew(node: HTMLElement, id: number) {
    if (id === active) node.focus();
  }
  function resize(by: number) {
    size = Math.max(6, Math.min(72, size + by));
    const item = written.find((w) => w.id === active);
    if (item) item.size = size;
  }

  let moving: { item: Written; x: number; y: number; from: { x: number; y: number } } | null = null;
  function grab(item: Written, e: PointerEvent) {
    e.stopPropagation();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    moving = { item, x: e.clientX, y: e.clientY, from: { x: item.x, y: item.y } };
  }
  function move(e: PointerEvent) {
    if (!moving || !sheet) return;
    const box = sheet.getBoundingClientRect();
    moving.item.x = Math.max(0, Math.min(0.98, moving.from.x + (e.clientX - moving.x) / box.width));
    moving.item.y = Math.max(0, Math.min(0.98, moving.from.y + (e.clientY - moving.y) / box.height));
  }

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

  // How large the page is shown: 1 fills the column. Zoomed in, it is drawn finer.
  let zoom = $state(1);
  const sharp = $derived(zoom > 1.5 ? 2400 : 1000);

  // Draw the current page; drop the previous picture when the page or file changes.
  $effect(() => {
    if (!source) return;
    let made = "";
    let gone = false;
    renderThumb($state.snapshot(source), page, sharp).then(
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
      written = [];
      spotted = null;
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

  /** Puts the signature wherever the document asks for one, on every page. */
  let looking = $state(false);
  let spotted = $state<number | null>(null);
  async function addWhereAsked() {
    if (!source) return;
    looking = true;
    problem = "";
    try {
      const spots = await findSignatureSpots($state.snapshot(source), ratio);
      placed.push(...spots.map((spot) => ({ ...spot, id: nextId++ })));
      spotted = spots.length;
      if (spots.length) page = spots[0].page;
    } catch (e) {
      problem = errorText(e);
    } finally {
      looking = false;
    }
  }

  /** A new copy of the signature, at most a third of the page wide, in the lower right. */
  function add() {
    const { width, height } = info[page];
    // Never taller than a signature line or two, whatever the shape of the drawing.
    const h = Math.min(0.08, (0.32 * width) / (ratio * height));
    const w = (h * ratio * height) / width;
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

  async function store() {
    if (!source) return;
    const out = await save({
      defaultPath: joinPath(folderOf(source.path), `${stem(source.path)}-${placed.length ? "signed" : "filled"}.pdf`),
      filters: [{ name: "PDF", extensions: ["pdf"] }],
    });
    if (!out) return;
    busy = true;
    problem = saved = "";
    try {
      const png = placed.length ? new Uint8Array(await (await fetch(signature)).arrayBuffer()) : null;
      // The engine wants the line text sits on, not the top of its box.
      const down = baseline();
      const marks = filled.map(({ page, kind, x, y, size, text }) => ({
        page, kind, x, size,
        y: kind === "Text" ? y + (down * size) / info[page].height : y,
        text: text.replace(/\s+$/, ""),
      }));
      await signPdf($state.snapshot(source), png, placed.map(({ page, x, y, w, h }) => ({ page, x, y, w, h })), marks, out);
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
      <button class="quiet" class:on={adding === "text"} onclick={() => (adding = "text")}>{t("Text")}</button>
      <button class="quiet" class:on={adding === "date"} onclick={() => (adding = "date")}>{t("Today's date")}</button>
      <button class="quiet" class:on={adding === "check"} onclick={() => (adding = "check")} aria-label={t("Tick")}>✓</button>
      <button class="quiet" class:on={adding === "cross"} onclick={() => (adding = "cross")} aria-label={t("Cross")}>✕</button>
      <span class="rule" aria-hidden="true"></span>
      <span class="soft">{t("Size")}</span>
      <button class="square" onclick={() => resize(-1)} aria-label={t("Smaller")}>−</button>
      <span class="size">{size}</span>
      <button class="square" onclick={() => resize(1)} aria-label={t("Larger")}>+</button>
      <span class="grow"></span>
      <button class="square" onclick={() => (zoom = clampZoom(zoom / 1.25))} disabled={zoom <= MIN_ZOOM} aria-label={t("Zoom out")}>−</button>
      <button class="quiet percent" onclick={() => (zoom = 1)} title={t("Back to full page width")}>{Math.round(zoom * 100)}%</button>
      <button class="square" onclick={() => (zoom = clampZoom(zoom * 1.25))} disabled={zoom >= MAX_ZOOM} aria-label={t("Zoom in")}>+</button>
    </div>
  {/if}
  <div class="work">
    {#if !source}
      <DropZone accept={["pdf"]} multiple={false} label={t("a PDF file")} onfiles={load} />
    {:else}
      <div class="columns">
        <div class="pageside">
          <div class="zoomed">
          <div
            class="sheet"
            use:pinch={(factor) => (zoom = clampZoom(zoom * factor))}
            style:width="{zoom * 100}%"
            role="application"
            aria-label={t("Page, click to write on it")}
            bind:this={sheet}
            bind:clientWidth={sheetWidth}
            style:aspect-ratio="{info[page].width} / {info[page].height}"
            onpointerdown={write}
            onpointermove={move}
            onpointerup={() => (moving = null)}
            onpointercancel={() => (moving = null)}
          >
            {#each writtenHere as item (item.id)}
              <div
                class="written"
                class:active={item.id === active}
                role="group"
                style:left="{item.x * 100}%"
                style:top="{item.y * 100}%"
                style:font-size="{item.size * scale}px"
                onpointerdown={(e) => (e.stopPropagation(), (active = item.id), (size = item.size))}
              >
                <span class="grip" role="slider" tabindex="-1" aria-label={t("Move")} aria-valuenow={Math.round(item.x * 100)} onpointerdown={(e) => grab(item, e)}>⠿</span>
                {#if item.kind === "Text"}
                  <div
                    class="words"
                    contenteditable="plaintext-only"
                    role="textbox"
                    tabindex="0"
                    aria-label={t("Text")}
                    spellcheck="false"
                    bind:innerText={item.text}
                    use:focusNew={item.id}
                    onblur={() => item.text.trim() || (written = written.filter((w) => w.id !== item.id))}
                  ></div>
                {:else}
                  <svg viewBox="0 0 10 10" aria-label={item.kind === "Check" ? t("Tick") : t("Cross")}>
                    <path d={item.kind === "Check" ? "M1.2 5 4 8.2 8.8 1.4" : "M1.6 1.6 8.4 8.4M1.6 8.4 8.4 1.6"} />
                  </svg>
                {/if}
                <button class="remove" aria-label={t("Remove")} onpointerdown={(e) => e.stopPropagation()} onclick={() => (written = written.filter((w) => w.id !== item.id))}>✕</button>
              </div>
            {/each}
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
        </div>

        <aside>
          <p class="soft">{t("Click on the page where it should go, then type. Drag the dots to move it.")}</p>
          <span class="probe words" bind:this={probe} aria-hidden="true"><i></i>x</span>

          <h2>{t("Your signature")}</h2>
          {#if signature}
            <div class="preview"><img src={signature} alt={t("Your signature")} /></div>
            <button class="primary" onclick={addWhereAsked} disabled={looking}>{looking ? t("Searching…") : t("Add wherever a signature is asked for")}</button>
            <div class="row pair">
              <button class="grow" onclick={add}>{t("Add to this page")}</button>
              <button onclick={() => (signature = "")}>{t("Change")}</button>
            </div>
            {#if spotted !== null}
              <p class="soft" role="status">
                {spotted
                  ? count(spotted, "Added in {n} place. Check it and move it if needed.", "Added in {n} places. Check each one and move it if needed.")
                  : t("Found no place asking for a signature. Add it by hand.")}
              </p>
            {/if}
            <p class="soft">{t("Drag the signature where it belongs. Pull its corner to resize.")}</p>
            <p class="soft">
              {t("Your signature is kept on this computer for next time.")}
              <button class="quiet link" onclick={forget}>{t("Forget it")}</button>
            </p>
          {:else}
            <SignaturePad onready={keep} />
            <button onclick={importPicture}>{t("Import a picture…")}</button>
            <p class="soft">{t("A photo of your signature on white paper works: the paper is removed.")}</p>
          {/if}

          <h2>{t("My details")}</h2>
          {#each known as field (field.id)}
            <button class="detail" class:on={adding === field.id} onclick={() => (adding = field.id)}>
              <span class="soft">{t(field.label)}</span><span>{details[field.id]}</span>
            </button>
          {/each}
          <details class="mine" open={known.length === 0}>
            <summary>{known.length ? t("Edit my details") : t("Add my details")}</summary>
            {#each fields as field (field.id)}
              <label>
                {t(field.label)}
                {#if field.id === "address"}
                  <textarea rows="2" bind:value={details[field.id]} autocomplete="off" spellcheck="false"></textarea>
                {:else}
                  <input type="text" bind:value={details[field.id]} autocomplete="off" spellcheck="false" />
                {/if}
              </label>
            {/each}
            <p class="soft">{t("Kept on this computer only. Each one you fill in becomes a button here.")}</p>
          </details>
        </aside>
      </div>
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  {#if source}
    <div class="actions row">
      <button class="square" onclick={() => page--} disabled={page === 0} aria-label={t("Previous page")}>‹</button>
      <span>{t("Page {done} of {total}", { done: page + 1, total: info.length })}</span>
      <button class="square" onclick={() => page++} disabled={page >= info.length - 1} aria-label={t("Next page")}>›</button>
      <span class="soft name">{fileName(source.path)}</span>
      <button class="quiet" onclick={() => (source = null)} disabled={busy}>{t("Choose another")}</button>
      {#if placed.length}<span class="soft">{t("This adds a picture of your signature. It is not a certified digital signature.")}</span>{/if}
      <span class="grow"></span>
      {#if saved}
        <span class="ok">{t("Saved {name}", { name: fileName(saved) })}</span>
        <button onclick={() => revealItemInDir(saved)}>{t("Show in folder")}</button>
      {/if}
      {#if placed.length}<span class="soft">{count(placed.length, "{n} signature placed", "{n} signatures placed")}</span>{/if}
      <button class="primary" onclick={store} disabled={busy || (placed.length === 0 && filled.length === 0)}>
        {busy ? t("Saving…") : placed.length ? t("Save signed PDF") : t("Save filled PDF")}
      </button>
    </div>
  {/if}
</section>

<style>
  .toolbar { gap: 4px; padding: 8px 28px; margin-top: 14px; background: var(--sheet); border-block: 1px solid var(--line); }
  .toolbar .soft { margin-left: 4px; font-size: 13px; }
  .rule { width: 1px; height: 22px; margin: 0 6px; background: var(--line); }
  .square { width: 34px; padding: 0; }
  .percent { min-width: 56px; }
  .columns { display: grid; grid-template-columns: minmax(0, 1fr) 270px; gap: 20px; align-items: start; }
  .name { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; max-width: 30ch; }
  /* The page at the full width of its column, keeping its shape; the work area scrolls. */
  .zoomed { overflow-x: auto; padding: 4px; }
  .sheet {
    position: relative;
    background: #fff;
    box-shadow: var(--lift);
  }
  .sheet { cursor: text; }
  .sheet > img { display: block; width: 100%; height: 100%; pointer-events: none; }
  /* Typed text is shown as it will be written: same typeface, size and line spacing. */
  .words { font-family: Helvetica, Arial, "Liberation Sans", sans-serif; line-height: 1.2; white-space: pre; color: #000; }
  .written { position: absolute; display: flex; }
  .written .words { min-width: 0.5em; outline: none; cursor: text; -webkit-user-select: text; user-select: text; }
  .written svg { width: 1em; height: 1em; display: block; }
  .written path { fill: none; stroke: #000; stroke-width: 1.1; stroke-linecap: round; stroke-linejoin: round; }
  .written.active, .written:hover { outline: 1px dashed var(--blue); outline-offset: 2px; }
  .written .grip, .written .remove { display: none; }
  .written.active .grip, .written:hover .grip { display: block; }
  .written.active .remove, .written:hover .remove { display: block; }
  /* Beside the text, not on it. */
  .written .remove { top: 50%; right: auto; left: 100%; translate: 6px -50%; }
  .grip {
    position: absolute;
    right: 100%;
    top: 50%;
    translate: -3px -50%;
    font-size: 14px;
    line-height: 1;
    padding: 2px;
    color: var(--blue);
    cursor: move;
    touch-action: none;
  }
  .probe { position: absolute; visibility: hidden; font-size: 100px; pointer-events: none; }
  .probe i { display: inline-block; width: 0; height: 0; }
  .size { min-width: 2ch; text-align: center; }
  .detail { display: flex; justify-content: space-between; gap: 12px; text-align: left; }
  .detail span:last-child { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .detail.on .soft { color: inherit; }
  .pair { gap: 8px; flex-wrap: nowrap; }
  .mine summary { cursor: pointer; font-size: 13px; }
  .mine label { display: grid; gap: 3px; margin-top: 8px; font-size: 13px; }
  .mine textarea {
    border: 1px solid var(--line);
    background: var(--sheet);
    color: inherit;
    font: inherit;
    border-radius: 6px;
    padding: 6px 10px;
    resize: vertical;
  }
  .mine p { margin-top: 8px; }
  aside h2:not(:first-child) { margin-top: 8px; }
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
  /* Stays in view while the page scrolls, and scrolls by itself in a short window. */
  aside { position: sticky; top: 0; max-height: calc(100vh - 250px); overflow-y: auto; display: grid; grid-template-columns: minmax(0, 1fr); gap: 10px; align-content: start; background: var(--sheet); padding: 16px; border: 1px solid var(--line); border-radius: 8px; }
  aside h2:not(:first-of-type) { margin-top: 10px; }
  aside p { font-size: 13px; }
  .preview { background: #fff; border: 1px solid var(--line); border-radius: 6px; padding: 10px; display: grid; place-items: center; min-height: 80px; }
  .preview img { max-width: 100%; max-height: 110px; }
  .link { padding: 0 2px; text-decoration: underline; font-size: inherit; }
</style>
