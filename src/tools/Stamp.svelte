<script lang="ts">
  import { stampBatch, type Stamp, type StampPosition } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import JobPanel from "../lib/JobPanel.svelte";

  let mode = $state<"watermark" | "numbers">("watermark");
  let text = $state("");
  let position = $state<StampPosition>("BottomCenter");
  let format = $state<"Number" | "NumberOfTotal" | "PageOfTotal">("Number");
  let first = $state(1);

  const firstOk = $derived(Number.isInteger(first) && first >= 0);
  const ready = $derived(mode === "watermark" ? text.trim() !== "" : firstOk);
  const stamp = $derived<Stamp>(
    mode === "watermark" ? { kind: "Watermark", text } : { kind: "PageNumbers", position, format, first },
  );
</script>

<JobPanel
  accept={["pdf"]}
  label={t("PDF files")}
  actionLabel={mode === "watermark" ? t("Add watermark") : t("Add page numbers")}
  canRun={ready}
  run={(sources, outDir, onEvent) => stampBatch(sources, stamp, outDir, onEvent)}
>
  <fieldset class="row">
    <label class="choice"><input type="radio" bind:group={mode} value="watermark" /> {t("Watermark")}</label>
    <label class="choice"><input type="radio" bind:group={mode} value="numbers" /> {t("Page numbers")}</label>
  </fieldset>
  {#if mode === "watermark"}
    <div class="row">
      <label>{t("Text")} <input type="text" bind:value={text} placeholder={t("CONFIDENTIAL")} maxlength="60" /></label>
      <span class="soft">{t("Light grey, across each page from corner to corner.")}</span>
    </div>
  {:else}
    <div class="row">
      <label>{t("Where")}
        <select bind:value={position}>
          <option value="BottomCenter">{t("Bottom, centre")}</option>
          <option value="BottomRight">{t("Bottom, right")}</option>
          <option value="BottomLeft">{t("Bottom, left")}</option>
          <option value="TopCenter">{t("Top, centre")}</option>
          <option value="TopRight">{t("Top, right")}</option>
          <option value="TopLeft">{t("Top, left")}</option>
        </select>
      </label>
      <label>{t("Shown as")}
        <select bind:value={format}>
          <option value="Number">3</option>
          <option value="NumberOfTotal">3 / 10</option>
          <option value="PageOfTotal">Page 3 of 10</option>
        </select>
      </label>
      <label>{t("First page is number")} <input type="number" min="0" bind:value={first} /></label>
      {#if !firstOk}<span class="error" role="status">{t("Type a whole number, 0 or more.")}</span>{/if}
    </div>
  {/if}
  <p class="soft">{t("Originals are kept; stamped copies are saved next to them.")}</p>
</JobPanel>

<style>
  input[type="text"] { width: 240px; }
  input[type="number"] { width: 72px; }
</style>
