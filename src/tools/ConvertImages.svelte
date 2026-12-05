<script lang="ts">
  import { convertImagesBatch, IMAGE_EXTENSIONS, type ConvertOptions } from "../lib/api";
  import JobPanel from "../lib/JobPanel.svelte";

  let format = $state<ConvertOptions["format"]>("Jpeg");
  let quality = $state(85);
  let resize = $state(false);
  let side = $state(1920);

  const sideOk = $derived(!resize || (Number.isInteger(side) && side >= 1));
</script>

<JobPanel
  accept={IMAGE_EXTENSIONS}
  label="images"
  actionLabel="Convert"
  canRun={sideOk}
  showSizes
  run={(sources, outDir, onEvent) =>
    convertImagesBatch(sources.map((s) => s.path), { format, quality, max_side: resize ? side : null }, outDir, onEvent)}
>
  <div class="row">
    <fieldset class="row">
      <span class="soft">Convert to</span>
      <label class="choice"><input type="radio" bind:group={format} value="Jpeg" /> JPG</label>
      <label class="choice"><input type="radio" bind:group={format} value="Png" /> PNG</label>
      <label class="choice"><input type="radio" bind:group={format} value="Webp" /> WebP</label>
    </fieldset>
    {#if format === "Jpeg"}
      <label class="choice">Quality <input type="range" min="30" max="100" bind:value={quality} /> {quality}</label>
    {:else if format === "Webp"}
      <span class="soft">Lossless, so files can be large.</span>
    {/if}
  </div>
  <div class="row">
    <label class="choice"><input type="checkbox" bind:checked={resize} /> Make smaller</label>
    {#if resize}
      <label class="choice">Longest side <input type="number" min="1" bind:value={side} /> pixels</label>
      {#if !sideOk}<span class="error" role="status">Type a whole number, 1 or more.</span>{/if}
    {/if}
    <span class="soft">Photos come out upright. Originals are kept.</span>
  </div>
</JobPanel>

<style>
  input[type="number"] { width: 90px; }
</style>
