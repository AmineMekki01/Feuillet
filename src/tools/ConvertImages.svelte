<script lang="ts">
  import { convertImagesBatch, IMAGE_EXTENSIONS, type ConvertOptions, type ImageSize } from "../lib/api";
  import { t } from "../lib/i18n.svelte";
  import JobPanel from "../lib/JobPanel.svelte";

  let format = $state<ConvertOptions["format"]>("Jpeg");
  let quality = $state(85);
  let sizing = $state<"keep" | "longest" | "percent" | "exact">("keep");
  let side = $state(1920);
  let percent = $state(50);
  let width = $state(800);
  let height = $state(800);
  let fill = $state(false);
  let limit = $state(false);
  let under = $state(1);
  let unit = $state<"KB" | "MB">("MB");

  const whole = (n: number, max: number) => Number.isInteger(n) && n >= 1 && n <= max;
  const size = $derived.by((): ImageSize | null | "bad" => {
    if (sizing === "keep") return null;
    if (sizing === "longest") return whole(side, 30000) ? { Longest: side } : "bad";
    if (sizing === "percent") return whole(percent, 1000) ? { Percent: percent } : "bad";
    if (!whole(width, 30000) || !whole(height, 30000)) return "bad";
    return fill ? { Fill: { width, height } } : { Fit: { width, height } };
  });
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
    <label class="choice">
      {t("Size")}
      <select bind:value={sizing}>
        <option value="keep">{t("Keep the size")}</option>
        <option value="percent">{t("Percentage")}</option>
        <option value="exact">{t("Width and height")}</option>
        <option value="longest">{t("Longest side")}</option>
      </select>
    </label>
    {#if sizing === "percent"}
      <label class="choice"><input type="number" min="1" max="1000" bind:value={percent} aria-label={t("Percentage")} /> %</label>
    {:else if sizing === "longest"}
      <label class="choice"><input type="number" min="1" bind:value={side} aria-label={t("Longest side")} /> {t("pixels")}</label>
    {:else if sizing === "exact"}
      <span class="choice">
        <input type="number" min="1" bind:value={width} aria-label={t("Width")} /> ×
        <input type="number" min="1" bind:value={height} aria-label={t("Height")} /> {t("pixels")}
      </span>
      <select bind:value={fill} aria-label={t("How to fit")}>
        <option value={false}>{t("Fit inside, keep the proportions")}</option>
        <option value={true}>{t("Exactly this size, edges cut off")}</option>
      </select>
    {/if}
    {#if size === "bad"}<span class="error" role="status">{t("Type a whole number, 1 or more.")}</span>{/if}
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
