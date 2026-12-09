<script lang="ts">
  // How large pictures come out. `value` is "bad" while what is typed cannot be used.
  import type { ImageSize } from "./api";
  import { t } from "./i18n.svelte";

  let { value = $bindable() }: { value: ImageSize | null | "bad" } = $props();

  let sizing = $state<"keep" | "longest" | "percent" | "exact">("keep");
  let side = $state(1920);
  let percent = $state(50);
  let width = $state(800);
  let height = $state(800);
  let fill = $state(false);

  const whole = (n: number, max: number) => Number.isInteger(n) && n >= 1 && n <= max;
  $effect(() => {
    if (sizing === "keep") value = null;
    else if (sizing === "longest") value = whole(side, 30000) ? { Longest: side } : "bad";
    else if (sizing === "percent") value = whole(percent, 1000) ? { Percent: percent } : "bad";
    else if (!whole(width, 30000) || !whole(height, 30000)) value = "bad";
    else value = fill ? { Fill: { width, height } } : { Fit: { width, height } };
  });
</script>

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
{#if value === "bad"}<span class="error" role="status">{t("Type a whole number, 1 or more.")}</span>{/if}

<style>
  input[type="number"] { width: 84px; }
</style>
