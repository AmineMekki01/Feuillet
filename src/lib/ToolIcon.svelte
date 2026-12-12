<script lang="ts">
  // Pictograms drawn from sheets of paper, one per tool.
  let { id }: { id: string } = $props();
</script>

<svg viewBox="0 0 48 48" width="24" height="24" aria-hidden="true">
  {#if id === "organize"}
    <rect class="sheet" x="6" y="12" width="20" height="26" /><rect class="sheet" x="14" y="8" width="20" height="26" /><rect class="sheet mark" x="22" y="14" width="20" height="26" />
  {:else if id === "split"}
    <rect class="sheet" x="6" y="10" width="15" height="28" /><rect class="sheet" x="27" y="10" width="15" height="28" /><path class="cut" d="M24 5v38" />
  {:else if id === "crop"}
    <rect class="sheet" x="6" y="6" width="36" height="36" /><rect class="mark" x="14" y="14" width="20" height="20" /><path class="stroke" d="M14 9v5H9M34 39v-5h5" />
  {:else if id === "compress"}
    <rect class="sheet" x="12" y="6" width="24" height="36" /><path class="stroke" d="M18 16l6 6 6-6M18 34l6-6 6 6" />
  {:else if id === "ocr"}
    <rect class="sheet" x="8" y="6" width="26" height="36" /><path class="stroke" d="M13 14h16M13 20h10M13 26h7" /><circle class="mark" cx="30" cy="30" r="8" /><path class="stroke" d="M36 36l6 6" />
  {:else if id === "sign"}
    <rect class="sheet" x="10" y="6" width="28" height="36" /><path class="stroke" d="M15 14h18M15 20h12" /><path class="band thin" d="M14 34c3-7 5-7 6-2s3 4 5-1 3-3 4 0 2 2 5 1" />
  {:else if id === "redact"}
    <rect class="sheet" x="10" y="6" width="28" height="36" /><path class="stroke" d="M15 14h18M15 34h10" /><rect class="ink" x="15" y="20" width="18" height="7" />
  {:else if id === "stamp"}
    <rect class="sheet" x="10" y="6" width="28" height="36" /><path class="band" d="M14 34 34 12" /><path class="stroke" d="M20 37h8" />
  {:else if id === "protect"}
    <rect class="sheet" x="10" y="6" width="28" height="36" /><rect class="mark" x="17" y="23" width="14" height="11" rx="1" /><path class="stroke" d="M20 23v-4a4 4 0 0 1 8 0v4" />
  {:else if id === "clean"}
    <rect class="sheet" x="10" y="6" width="28" height="36" /><path class="stroke" d="M15 14h18M15 20h10" /><circle class="mark" cx="29" cy="32" r="7" /><path class="stroke" d="M26 29l6 6m0-6-6 6" />
  {:else if id === "images-to-pdf"}
    <rect class="sheet" x="5" y="14" width="18" height="14" /><circle class="mark" cx="10" cy="19" r="2" /><path class="stroke" d="M25 24h6m-3-3 3 3-3 3" /><rect class="sheet" x="33" y="8" width="11" height="32" />
  {:else if id === "pdf-to-images"}
    <rect class="sheet" x="4" y="8" width="11" height="32" /><path class="stroke" d="M17 24h6m-3-3 3 3-3 3" /><rect class="sheet" x="25" y="14" width="18" height="14" /><circle class="mark" cx="30" cy="19" r="2" />
  {:else if id === "convert-images"}
    <rect class="sheet" x="5" y="8" width="20" height="16" /><rect class="sheet mark" x="23" y="24" width="20" height="16" /><path class="stroke" d="M32 10a8 8 0 0 1 6 8m-22 20a8 8 0 0 1-6-8" />
  {/if}
</svg>

<style>
  svg { flex: none; }
  .sheet { fill: var(--sheet); stroke: var(--ink); stroke-width: 2.4; }
  .mark { fill: var(--marker); stroke: var(--ink); stroke-width: 2.4; }
  .stroke, .cut { fill: none; stroke: var(--ink); stroke-width: 2.4; stroke-linecap: round; stroke-linejoin: round; }
  .cut { stroke-dasharray: 3 3; }
  .ink { fill: var(--ink); }
  .band { fill: none; stroke: var(--marker); stroke-width: 7; stroke-linecap: round; }
  .band.thin { stroke: var(--blue); stroke-width: 3; stroke-linejoin: round; }
</style>
