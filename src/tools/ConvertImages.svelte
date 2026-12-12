<script lang="ts">
  import { convertImagesBatch, IMAGE_EXTENSIONS, type ConvertOptions, type ImageSize } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import JobPanel from "../lib/JobPanel.svelte";
  import SizeOptions from "../lib/SizeOptions.svelte";

  let format = $state<ConvertOptions["format"]>("Jpeg");
  let quality = $state(85);
  let size = $state<ImageSize | null | "bad">(null);
  let limit = $state(false);
  let under = $state(1);
  let unit = $state<"KB" | "MB">("MB");

  const maxBytes = $derived(Math.round(under * (unit === "MB" ? 1024 * 1024 : 1024)));
  const limitOk = $derived(!limit || (Number.isFinite(under) && maxBytes >= 1024));
</script>

<JobPanel
  accept={IMAGE_EXTENSIONS}
  label={t("images")}
  actionLabel={t("Convert")}
  canRun={size !== "bad" && limitOk}
  showSizes
  run={(sources, outDir, onEvent) =>
    convertImagesBatch(
      sources.map((s) => s.path),
      { format, quality, size: size === "bad" ? null : size, max_bytes: limit ? maxBytes : null },
      outDir,
      onEvent,
    )}
>
  <div class="row">
    <fieldset class="row">
      <span class="soft">{t("Convert to")}</span>
      <label class="choice"><input type="radio" bind:group={format} value="Jpeg" /> JPG</label>
      <label class="choice"><input type="radio" bind:group={format} value="Png" /> PNG</label>
      <label class="choice"><input type="radio" bind:group={format} value="Webp" /> WebP</label>
    </fieldset>
    {#if format === "Jpeg"}
      <label class="choice">{t("Quality")} <input type="range" min="30" max="100" bind:value={quality} /> {quality}</label>
    {:else if format === "Webp"}
      <span class="soft">{t("Lossless, so files can be large.")}</span>
    {/if}
  </div>
  <div class="row">
    <SizeOptions bind:value={size} />
  </div>
  <div class="row">
    <label class="choice"><input type="checkbox" bind:checked={limit} /> {t("Keep each file under")}</label>
    {#if limit}
      <input type="number" min="0.1" step="0.1" bind:value={under} aria-label={t("Size")} />
      <select bind:value={unit} aria-label={t("Unit")}><option>KB</option><option>MB</option></select>
      {#if !limitOk}<span class="error" role="status">{t("Type a size of 1 KB or more.")}</span>{/if}
      <span class="soft">
        {format === "Jpeg" ? t("Quality is lowered first, then the picture is made smaller.") : t("The picture is made smaller until it fits.")}
      </span>
    {/if}
    <span class="grow"></span>
    <span class="soft">{t("Photos come out upright. Originals are kept.")}</span>
  </div>
</JobPanel>

<style>
  input[type="number"] { width: 84px; }
</style>
