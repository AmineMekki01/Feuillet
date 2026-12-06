<script lang="ts">
  import { compressBatch, type CompressLevel } from "../lib/api";
  import JobPanel from "../lib/JobPanel.svelte";

  let level = $state<CompressLevel>("Balanced");

  const levels: { value: CompressLevel; name: string; note: string }[] = [
    { value: "Light", name: "Light", note: "barely visible" },
    { value: "Balanced", name: "Balanced", note: "good for email" },
    { value: "Strong", name: "Strong", note: "smallest, images visibly softer" },
  ];
</script>

<JobPanel
  accept={["pdf"]}
  label="PDF files"
  actionLabel="Compress"
  showSizes
  run={(sources, outDir, onEvent) => compressBatch(sources, level, outDir, onEvent)}
>
  <fieldset class="row">
    {#each levels as l}
      <label class="choice">
        <input type="radio" bind:group={level} value={l.value} />
        {l.name} <span class="soft">{l.note}</span>
      </label>
    {/each}
  </fieldset>
  <p class="soft">Shrinks the photos and scans inside each PDF. Text stays sharp. Originals are kept.</p>
</JobPanel>
