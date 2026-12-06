<script lang="ts">
  import {
    isAppError, ocrEngines, ocrPage, ocrPageImage, ocrSave, ocrSaveText, pdfInfo,
    type JobEvent, type OcrEngine, type OcrLine, type Source,
  } from "../lib/api";
  import JobPanel from "../lib/JobPanel.svelte";
  import { readWithTesseract } from "../lib/tesseract";

  const about: Record<OcrEngine, { name: string; note: string }> = {
    System: { name: "Built into this computer", note: "The system's own recognition. Usually the most accurate." },
    Paddle: { name: "PaddleOCR", note: "Strong on photos and difficult scans. Latin alphabets." },
    Tesseract: { name: "Tesseract", note: "The classic engine. English and French." },
  };

  let engines = $state<OcrEngine[]>([]);
  let engine = $state<OcrEngine>("Paddle");
  let alsoText = $state(false);
  ocrEngines().then((list) => {
    engines = list;
    engine = list[0];
  });

  // The window drives recognition page by page, so each file can show which page it is on.
  async function run(sources: Source[], outDir: string, onEvent: (e: JobEvent) => void) {
    const using = engine;
    const withText = alsoText;
    for (const [index, source] of sources.entries()) {
      onEvent({ type: "Started", index });
      try {
        const total = (await pdfInfo(source)).pages.length;
        const pages: OcrLine[][] = [];
        for (let page = 0; page < total; page++) {
          onEvent({ type: "Progress", index, note: `Reading page ${page + 1} of ${total}` });
          pages.push(
            using === "Tesseract" ? await readWithTesseract(await ocrPageImage(source, page)) : await ocrPage(source, page, using),
          );
        }
        if (pages.every((lines) => lines.length === 0)) {
          onEvent({ type: "Skipped", index, reason: "No text found" });
          continue;
        }
        const saved = await ocrSave(source, pages, outDir);
        if (withText) {
          await ocrSaveText(source, pages.map((lines) => lines.map((l) => l.text).join("\n")).join("\n\n"), outDir);
        }
        onEvent({ type: "Finished", index, ...saved });
      } catch (e) {
        onEvent({ type: "Failed", index, error: isAppError(e) ? e : { kind: "Other", message: String(e), path: null } });
      }
    }
  }
</script>

<JobPanel accept={["pdf"]} label="scanned PDF files" actionLabel="Make searchable" {run}>
  <fieldset>
    <legend class="soft">Read the text with</legend>
    {#each engines as e}
      <label class="choice">
        <input type="radio" bind:group={engine} value={e} />
        {about[e].name} <span class="soft">{about[e].note}</span>
      </label>
    {/each}
  </fieldset>
  <label class="choice"><input type="checkbox" bind:checked={alsoText} /> Also save the text as a .txt file</label>
  <p class="soft">The pages look the same; the text becomes searchable and can be copied. Originals are kept.</p>
</JobPanel>

<style>
  fieldset { display: grid; gap: 6px; }
  legend { padding: 0; margin-bottom: 4px; }
</style>
