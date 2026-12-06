<script lang="ts">
  import { save } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import {
    errorText, fileName, folderOf, isAppError, joinPath, ocrEngines, ocrPage, ocrPageImage, ocrSave, pdfInfo,
    saveText, stem, withPassword,
    type OcrEngine, type OcrLine, type Source,
  } from "../lib/api";
  import DropZone from "../lib/DropZone.svelte";
  import { readWithTesseract } from "../lib/tesseract";

  const about: Record<OcrEngine, { name: string; note: string }> = {
    System: { name: "Built into this computer", note: "Apple's own recognition. Usually the most accurate here." },
    Paddle: { name: "PaddleOCR", note: "Strong on photos and difficult scans. Latin alphabets." },
    Tesseract: { name: "Tesseract", note: "The classic engine. English and French." },
  };

  let engines = $state<OcrEngine[]>([]);
  let engine = $state<OcrEngine>("Paddle");
  ocrEngines().then((list) => {
    engines = list;
    engine = list[0];
  });

  let source = $state<Source | null>(null);
  let total = $state(0);
  let busy = $state(false);
  let stop = false;
  let done = $state(0);
  let pages = $state<OcrLine[][]>([]);
  let summary = $state("");
  let problem = $state("");
  let saved = $state("");

  const text = $derived(pages.map((lines) => lines.map((l) => l.text).join("\n")).join("\n\n"));
  const finished = $derived(!busy && pages.length === total && total > 0);

  async function load([path]: string[]) {
    const next: Source = { path };
    problem = "";
    try {
      total = (await withPassword(next, pdfInfo)).pages.length;
      source = next;
      pages = [];
      summary = saved = "";
    } catch (e) {
      if (!(isAppError(e) && e.kind === "Cancelled")) problem = errorText(e);
    }
  }

  async function read() {
    if (!source) return;
    const file = $state.snapshot(source);
    const using = engine;
    busy = true;
    stop = false;
    problem = summary = saved = "";
    pages = [];
    done = 0;
    const began = performance.now();
    try {
      for (let page = 0; page < total && !stop; page++) {
        const lines =
          using === "Tesseract" ? await readWithTesseract(await ocrPageImage(file, page)) : await ocrPage(file, page, using);
        pages.push(lines);
        done = page + 1;
      }
      if (!stop) {
        const lines = pages.reduce((sum, p) => sum + p.length, 0);
        const seconds = ((performance.now() - began) / 1000).toFixed(1);
        summary = `${about[using].name}: ${lines} ${lines === 1 ? "line" : "lines"} on ${total} ${total === 1 ? "page" : "pages"} in ${seconds} s`;
      }
    } catch (e) {
      problem = errorText(e);
    } finally {
      if (pages.length !== total) pages = [];
      busy = false;
    }
  }

  async function write(kind: "pdf" | "txt") {
    if (!source) return;
    const out = await save({
      defaultPath: joinPath(folderOf(source.path), `${stem(source.path)}${kind === "pdf" ? "-searchable.pdf" : ".txt"}`),
      filters: [kind === "pdf" ? { name: "PDF", extensions: ["pdf"] } : { name: "Text", extensions: ["txt"] }],
    });
    if (!out) return;
    problem = saved = "";
    try {
      if (kind === "pdf") await ocrSave($state.snapshot(source), $state.snapshot(pages), out);
      else await saveText(out, text);
      saved = out;
    } catch (e) {
      problem =
        isAppError(e) && e.kind === "OutputIsInput" ? "Choose a different name: this would overwrite the file you opened." : errorText(e);
    }
  }
</script>

<section class="tool">
  <div class="work">
    {#if !source}
      <DropZone accept={["pdf"]} multiple={false} label="a scanned PDF" onfiles={load} />
    {:else}
      <p><strong>{fileName(source.path)}</strong> <span class="soft">{total} {total === 1 ? "page" : "pages"}</span>
        <button class="quiet" onclick={() => (source = null)} disabled={busy}>Choose another</button></p>

      <fieldset disabled={busy}>
        <legend class="soft">Read the text with</legend>
        {#each engines as e}
          <label class="choice">
            <input type="radio" bind:group={engine} value={e} />
            {about[e].name} <span class="soft">{about[e].note}</span>
          </label>
        {/each}
      </fieldset>

      {#if busy}
        <progress value={done} max={total} aria-label="Pages read"></progress>
        <p class="soft" role="status">Reading page {Math.min(done + 1, total)} of {total}</p>
      {/if}
      {#if summary}<p role="status">{summary}</p>{/if}
      {#if finished}
        <label class="found">
          <span class="soft">Text found. Try another engine above to compare.</span>
          <textarea readonly rows="12" value={text}></textarea>
        </label>
      {/if}
      {#if saved}<p class="ok">Saved {fileName(saved)}</p>{/if}
    {/if}
    {#if problem}<p class="error" role="alert">{problem}</p>{/if}
  </div>

  {#if source}
    <div class="actions row">
      {#if saved}<button onclick={() => revealItemInDir(saved)}>Show in folder</button>{/if}
      <span class="grow"></span>
      {#if busy}
        <button onclick={() => (stop = true)}>Stop</button>
      {:else}
        {#if finished}
          <button onclick={() => write("txt")}>Save text</button>
          <button onclick={() => write("pdf")}>Save searchable PDF</button>
        {/if}
        <button class="primary" onclick={read}>{finished ? "Read again" : "Read text"}</button>
      {/if}
    </div>
  {/if}
</section>

<style>
  .work { display: grid; gap: 14px; align-content: start; }
  fieldset { display: grid; gap: 8px; }
  legend { padding: 0; margin-bottom: 6px; }
  progress { width: min(420px, 100%); accent-color: var(--blue); }
  .found { display: grid; gap: 6px; }
  textarea {
    width: 100%;
    resize: vertical;
    font: 13px/1.5 ui-monospace, Menlo, Consolas, monospace;
    color: inherit;
    background: var(--sheet);
    border: 1px solid var(--line);
    border-radius: 6px;
    padding: 10px;
    -webkit-user-select: text;
    user-select: text;
  }
</style>
